//! `approval`: whole turns of the chat screen's agent loop in which the model calls Write, with
//! the screen's prompter (`chat_approval::ScreenPrompter`) and this test in the screen's place:
//! it keeps the approval queue from the turn's events, paints the screen with the approval panel
//! in place of the input box, and answers with the panel's keys. Expected panel rows, statuses
//! and model texts are the original's (lanes/t3/approval_probe.ts).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use polybius::chat_agent::{TurnSpec, run_turn};
use polybius::chat_approval::{
    ApprovalEvent, PlanReviewOutcome, ScreenPrompter, bottom_panel, fit_plan_review,
    plan_review_key,
};
use polybius::chat_client::{Endpoint, NetEvent, Sampling, TurnEnd};
use polybius::chat_parts::PartKind;
use polybius::chat_session::{ChatSession, PrefixInput, request_prefix};
use polybius::chat_state::{Conversation, Item};
use polybius::chat_tools::ChatTools;
use polybius::chat_tools_exec::ports_with;
use polybius::chat_view::{Frame, Ui, build, panel_content_width};
use serde_json::{Value, json};
use zc_adapters::exec::NodeExecutionAdapterOptions;
use zc_adapters::skills::index::{NodeSkillAdapter, NodeSkillAdapterOptions};
use zc_adapters::skills::roots::SkillRootResolutionOptions;
use zc_aisdk::fetch::{Canned, CannedFetch, SharedFetch};
use zc_aisdk::prompt::{Content, ModelMessage};
use zc_contracts::interfaces::http_client_port::{
    HttpClientPort, HttpClientPortError, HttpClientRequest, HttpClientResponse,
    HttpClientRunOptions,
};
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_rt::{CancelReason, CancelToken, mailbox};
use zc_term::event::{KeyCode, KeyEvent, Mods};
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
use zc_tui::app_selection_keyboard::TuiKeyEvent;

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

/// A step in which the model calls `name` with `input`.
fn tool_step(id: &str, name: &str, input: &Value) -> Canned {
    let arguments = input.to_string();
    sse(&[
        choice(
            json!({"tool_calls": [{"index": 0, "id": id, "type": "function", "function": {"name": name, "arguments": arguments}}]}),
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
    let session = ChatSession::new(dir.to_str().unwrap());
    drive_in(&session, steps, answers)
}

/// [`drive`] in a session the caller prepared (its mode, its project rules).
fn drive_in(session: &ChatSession, steps: Vec<Canned>, answers: Vec<Option<Vec<&str>>>) -> Driven {
    let fetch = CannedFetch::new(steps);
    let shared: SharedFetch = fetch.clone();
    let (tx, rx) = mailbox();
    let mut chat = Conversation::new(Some("m".to_string()), None);
    let (turn, messages) = chat.begin_turn("write the file", &[]);
    let session = session.clone();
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
        // A plan review takes the plan rows of the screen, as `App::draw` fits it.
        if let Some(review) = queue
            .first_mut()
            .and_then(|first| first.plan_review.as_mut())
        {
            fit_plan_review(review, panel_content_width(COLS, true), ROWS);
        }
        // A prompt is answered once its status arrived (the requester queues, then sets it).
        if let Some(first) = queue.first()
            && status.is_some()
        {
            let reviews_plan = first.plan_review.is_some();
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
                Some(keys) if reviews_plan => {
                    for key in keys {
                        for event in plan_keys(key) {
                            match plan_review_key(&event, &mut queue, 0) {
                                PlanReviewOutcome::Open => {}
                                PlanReviewOutcome::Hint(text)
                                | PlanReviewOutcome::Answered(text) => statuses.push(text),
                            }
                        }
                    }
                }
                Some(keys) => {
                    for key in keys {
                        handle_approval_key(
                            &TuiKeyEvent::named(key),
                            &mut queue,
                            &mut |text| statuses.push(text),
                            0,
                        );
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

/// The keys of one plan review answer: `text:<typed>` types each character, the other names are
/// the keys (`return`, `escape`, `tab`, `up`, `down`, `pageup`, `pagedown`, `backspace`).
fn plan_keys(name: &str) -> Vec<KeyEvent> {
    let key = |code| KeyEvent {
        code,
        mods: Mods::NONE,
    };
    if let Some(text) = name.strip_prefix("text:") {
        return text.chars().map(|c| key(KeyCode::Char(c))).collect();
    }
    vec![key(match name {
        "return" => KeyCode::Enter,
        "escape" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "backspace" => KeyCode::Backspace,
        other => panic!("no plan review key {other}"),
    })]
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
fn always_allow_in_this_project_grants_the_whole_tool() {
    // The user's order: "Always allow in this project" on one Write grants every later Write in
    // this project (the original would grant only a.txt), and the panel says so.
    let dir = scratch("project");
    let path = dir.join("a.txt").display().to_string();
    let other = dir.join("b.txt").display().to_string();
    let session = ChatSession::new(dir.to_str().unwrap());
    let driven = drive_in(
        &session,
        vec![
            write_step("call_1", &path, "one\n"),
            write_step("call_2", &path, "two\n"),
            write_step("call_3", &other, "b\n"),
            answer_step("Done."),
        ],
        vec![Some(vec!["up", "return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(driven.screens.len(), 1);
    find(
        &driven.screens[0],
        "Always allow grants: every Write call in this project",
    );
    assert!(
        !driven.screens[0]
            .iter()
            .any(|row| row.contains("Exact command only"))
    );
    assert_eq!(
        driven.statuses,
        ["Permission approved for this project for Write."]
    );
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "two\n");
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "b\n");
    assert_eq!(
        tool_rows(&driven.chat),
        [
            (ToolPartStatus::Completed, None),
            (ToolPartStatus::Completed, None),
            (ToolPartStatus::Completed, None)
        ]
    );
    // The rule holds for the next turn of the session.
    let third = dir.join("c.txt").display().to_string();
    let next = drive_in(
        &session,
        vec![write_step("call_4", &third, "c\n"), answer_step("Done.")],
        Vec::new(),
    );
    assert!(next.screens.is_empty());
    assert_eq!(fs::read_to_string(dir.join("c.txt")).unwrap(), "c\n");
    let _ = fs::remove_dir_all(&dir);
}

/// The user's order for Bash: "Always allow in this project" on one command lets a different
/// Bash command run without the panel; a Write still asks; a dangerous command still asks, with
/// the single-use confirmation (Allow once, Deny).
#[test]
fn always_allow_on_bash_covers_other_commands_but_not_dangerous_ones_or_writes() {
    let dir = scratch("bash-tool-rule");
    let session = ChatSession::new(dir.to_str().unwrap());
    let path = dir.join("w.txt").display().to_string();
    let driven = drive_in(
        &session,
        vec![
            bash_step("call_1", "echo one > one.txt"),
            bash_step("call_2", "echo two > two.txt"),
            write_step("call_3", &path, "w\n"),
            bash_step("call_4", "rm -rf one.txt"),
            answer_step("Done."),
        ],
        vec![
            Some(vec!["up", "return"]),
            Some(vec!["return"]),
            Some(vec!["return"]),
        ],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    // Three panels: the first Bash command, the Write, the dangerous command.
    assert_eq!(driven.screens.len(), 3);
    // (Rows wrap at the panel's width: the needles are the first rows' words.)
    find(
        &driven.screens[0],
        "Always allow grants: every Bash command in this project",
    );
    find(&driven.screens[0], "(dangerous commands still ask)");
    find(&driven.screens[1], "Approval required: Write");
    let dangerous = &driven.screens[2];
    find(dangerous, "Approval required: Bash");
    find(
        dangerous,
        "Dangerous command requires your approval for this",
    );
    assert!(
        !dangerous
            .iter()
            .any(|row| row.contains("Always allow in this project"))
    );
    assert_eq!(
        driven.statuses,
        [
            "Permission approved for this project for Bash.",
            "Permission denied for Write.",
            "Permission denied for Bash."
        ]
    );
    assert_eq!(fs::read_to_string(dir.join("two.txt")).unwrap(), "two\n");
    assert!(dir.join("one.txt").exists(), "the denied rm did not run");
    assert!(!dir.join("w.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

/// Guarded mode (the user's "yolo"): commands run without the panel; a dangerous one asks once
/// (Allow once, Deny); yolo mode asks for nothing at all.
#[test]
fn guarded_mode_asks_only_before_dangerous_commands_and_yolo_never_asks() {
    let dir = scratch("guarded");
    let session = ChatSession::new(dir.to_str().unwrap());
    session.set_mode(zc_contracts::interfaces::session_port::CollaborationMode::Guarded);
    let path = dir.join("g.txt").display().to_string();
    let driven = drive_in(
        &session,
        vec![
            bash_step("call_1", "echo hi > hi.txt"),
            write_step("call_2", &path, "g\n"),
            bash_step("call_3", "rm -rf hi.txt"),
            answer_step("Done."),
        ],
        vec![Some(vec!["return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(driven.screens.len(), 1);
    let panel = &driven.screens[0];
    find(panel, "Dangerous command requires your approval for this");
    find(panel, "  Allow once");
    assert!(
        !panel
            .iter()
            .any(|row| row.contains("Always allow in this project"))
    );
    // The input box's title is the mode while it is drawn; here the panel replaced it.
    assert_eq!(driven.statuses, ["Permission denied for Bash."]);
    assert_eq!(fs::read_to_string(dir.join("g.txt")).unwrap(), "g\n");
    assert!(dir.join("hi.txt").exists());

    session.set_mode(zc_contracts::interfaces::session_port::CollaborationMode::Yolo);
    let yolo = drive_in(
        &session,
        vec![bash_step("call_4", "rm -rf hi.txt"), answer_step("Done.")],
        Vec::new(),
    );
    assert!(yolo.screens.is_empty());
    assert!(!dir.join("hi.txt").exists());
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

/// A long multi-line Bash command before it runs. The original
/// (lanes/t3/approval_long_command_probe.ts) cuts the input row at 120 cells with `...` and
/// shows the whole command in its scope row `Exact command only: <command>`; with the user's
/// tool-wide "always allow" that scope row is gone, so the input row carries the whole command,
/// uncut, and every line of it is painted.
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
    // The input row: every line of the command, in order, nothing cut.
    assert!(!screen.iter().any(|row| row.contains("out....")));
    assert!(!screen.iter().any(|row| row.contains("Exact command only")));
    // (The transcript's tool row above the panel shows the command too: look below the title.)
    let first = top + find(&screen[top..], "line 1: printf");
    let mut at = first;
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
    // Then what "Always allow" grants, then the choices.
    let grants = find(screen, "Always allow grants: every Bash command");
    assert!(grants > at);
    assert!(find(screen, "> Deny") > grants);
    assert_eq!(driven.statuses, ["Permission denied for Bash."]);
    let _ = fs::remove_dir_all(&dir);
}

/// The input box's title of `session`'s mode, as the screen draws it.
fn input_title(session: &ChatSession) -> String {
    let chat = Conversation::new(Some("m".to_string()), None);
    let ui = Ui {
        mode: session.tui_mode(),
        ..Ui::default()
    };
    paint_screen(&chat, &ui)
        .into_iter()
        .find(|row| row.contains("\u{256d}\u{2500} ") && !row.contains("Approval"))
        .unwrap_or_default()
}

/// THE USER'S YOLO TOGGLE (F5, `/yolo`): on, a plain Bash command and a Write run without the
/// panel and `rm -rf x` asks once; off, the plain command asks again; the input box's title
/// changes each time.
#[test]
fn the_yolo_toggle_turns_questions_off_except_for_dangerous_commands() {
    let dir = scratch("yolo-toggle");
    let session = ChatSession::new(dir.to_str().unwrap());
    assert!(input_title(&session).contains(" Build "));
    assert!(session.set_yolo(None).starts_with("yolo ON:"));
    assert!(
        input_title(&session).contains("YOLO ON: dangerous commands still ask (f5 off)"),
        "{}",
        input_title(&session)
    );
    let path = dir.join("y.txt").display().to_string();
    let on = drive_in(
        &session,
        vec![
            bash_step("call_1", "echo y > plain.txt"),
            write_step("call_2", &path, "y\n"),
            bash_step("call_3", "rm -rf x"),
            answer_step("Done."),
        ],
        vec![Some(vec!["return"])],
    );
    assert_eq!(on.end, TurnEnd::Complete);
    assert_eq!(on.screens.len(), 1, "only the dangerous command asks");
    find(
        &on.screens[0],
        "Dangerous command requires your approval for this",
    );
    assert_eq!(fs::read_to_string(dir.join("plain.txt")).unwrap(), "y\n");
    assert_eq!(fs::read_to_string(dir.join("y.txt")).unwrap(), "y\n");

    assert_eq!(session.set_yolo(None), "yolo off: back to Build.");
    assert!(input_title(&session).contains(" Build "));
    let off = drive_in(
        &session,
        vec![
            bash_step("call_4", "echo z > plain.txt"),
            answer_step("Done."),
        ],
        vec![Some(vec!["return"])],
    );
    assert_eq!(off.screens.len(), 1, "the plain command asks again");
    find(&off.screens[0], "High risk tools require explicit approval");
    assert_eq!(fs::read_to_string(dir.join("plain.txt")).unwrap(), "y\n");
    let _ = fs::remove_dir_all(&dir);
}

/// The messages of request `index`.
fn request_messages(fetch: &CannedFetch, index: usize) -> Vec<Value> {
    let body: Value =
        serde_json::from_str(fetch.requests()[index].body.as_deref().unwrap()).unwrap();
    body["messages"].as_array().unwrap().clone()
}

/// The text of a message (string content, or its text parts joined).
fn message_text(message: &Value) -> String {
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

fn database_question() -> Value {
    json!({"questions": [{"question": "Which database should we use?", "header": "Database", "multiSelect": false, "options": [{"label": "SQLite (Recommended)", "description": "One file, no server"}, {"label": "Postgres", "description": "A server", "preview": "docker run postgres"}]}]})
}

/// AskUserQuestion: the turn parks on the question panel (the original's title, rows and
/// status in place of the input box); Down, Enter, Enter answers Postgres, and the model reads
/// the original's sentence with the chosen option's preview.
#[test]
fn ask_user_question_parks_the_turn_on_the_question_panel() {
    let dir = scratch("ask");
    let driven = drive(
        &dir,
        vec![
            tool_step("call_q", "AskUserQuestion", &database_question()),
            answer_step("Postgres it is."),
        ],
        vec![Some(vec!["down", "return", "return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(
        driven.statuses,
        [
            "Review answers, then press Enter to submit.",
            "Answered 1 clarification questions."
        ]
    );
    assert_eq!(
        tool_result(&driven.fetch, 1)["content"],
        json!(
            "User has answered your questions: \"Which database should we use?\"=\"Postgres\" selected preview:\ndocker run postgres. You can now continue with the user's answers in mind."
        )
    );
    let screen = &driven.screens[0];
    let top = find(screen, "Question 1/1: Database");
    assert!(screen[top].contains('\u{256d}'), "{}", screen[top]);
    assert!(screen[top + 2].contains("Which database should we use?"));
    assert!(screen[top + 3].contains("> (*) SQLite (Recommended) - One file, no server"));
    assert!(screen[top + 4].contains("  ( ) Postgres - A server"));
    assert!(screen[top + 5].contains("  ( ) Other - Type a custom answer"));
    assert!(screen[top + 6].contains("Enter answers, s skips, o edits Other, Esc declines"));
    assert!(
        screen[top + 9].contains('\u{2570}'),
        "the box is ten rows high"
    );
    find(screen, "Answer the clarification question.");
    assert_eq!(tool_rows(&driven.chat), [(ToolPartStatus::Completed, None)]);
    let _ = fs::remove_dir_all(&dir);
}

/// Escape on the question panel declines: the model reads `Denied in TUI`.
#[test]
fn a_declined_question_tells_the_model_denied_in_tui() {
    let dir = scratch("ask-declined");
    let driven = drive(
        &dir,
        vec![
            tool_step("call_q", "AskUserQuestion", &database_question()),
            answer_step("I will pick SQLite."),
        ],
        vec![Some(vec!["escape"])],
    );
    assert_eq!(driven.statuses, ["Clarification declined."]);
    assert_eq!(
        tool_result(&driven.fetch, 1)["content"],
        json!("Denied in TUI")
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Plan mode end to end: EnterPlanMode switches it on without a question and the next request
/// carries the full plan reminder after the tool result; ExitPlanMode asks for the plan's
/// approval, keeps the plan file, switches plan mode off, and the next request carries the
/// approved plan and the exit notice.
#[test]
fn plan_mode_is_entered_reminded_approved_and_left() {
    let dir = scratch("plan");
    let session = ChatSession::new(dir.to_str().unwrap());
    let driven = drive_in(
        &session,
        vec![
            tool_step("call_e", "EnterPlanMode", &json!({})),
            tool_step(
                "call_x",
                "ExitPlanMode",
                &json!({"plan": "1. Add the file\n2. Test it"}),
            ),
            answer_step("Starting."),
        ],
        vec![Some(vec!["return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(driven.statuses, ["Plan approved."]);
    let first = request_messages(&driven.fetch, 0);
    assert_eq!(message_text(first.last().unwrap()), "write the file");
    let second = request_messages(&driven.fetch, 1);
    let tool = &second[second.len() - 2];
    assert_eq!(tool["role"], "tool");
    assert!(message_text(tool).starts_with("Entered plan mode. You should now focus on exploring"));
    let reminder = message_text(second.last().unwrap());
    assert!(
        reminder.starts_with("<system-reminder>\nPlan mode is active. The user indicated"),
        "{reminder}"
    );
    assert!(reminder.ends_with("before implementation begins.\n</system-reminder>"));
    // The plan review (the original broker's question): the plan as text, Approve, the
    // feedback field, the help row; no standing grant.
    let screen = &driven.screens[0];
    let question = find(screen, "Review this implementation plan.");
    let below = [
        "1. Add the file",
        "2. Test it",
        "> Approve - Exit plan mode and start implementation.",
        "Feedback - type what the plan should change",
        "Enter confirms, Tab switches",
    ];
    for (offset, text) in below.iter().enumerate() {
        assert!(
            screen[question + 1 + offset].contains(text),
            "{text} under the question:\n{}",
            screen.join("\n")
        );
    }
    assert!(
        screen[question - 2].contains(" Plan "),
        "{}",
        screen.join("\n")
    );
    assert!(!screen.iter().any(|row| row.contains("Always allow")));
    assert!(!screen.iter().any(|row| row.contains("{\"plan\"")));
    let third = request_messages(&driven.fetch, 2);
    let tool = &third[third.len() - 2];
    assert_eq!(
        message_text(tool),
        "User has approved your plan. You can now start coding. Start with updating your todo list if applicable.\n\n## Approved Plan:\n1. Add the file\n2. Test it"
    );
    assert_eq!(
        message_text(third.last().unwrap()),
        "<system-reminder>\n## Exited Plan Mode\n\nYou have exited plan mode. You can now make edits, run tools, and take actions.\n</system-reminder>"
    );
    // The plan reminder of the second step stays in the history after its tool result.
    assert!(message_text(&third[third.len() - 4]).starts_with("<system-reminder>\nPlan mode"));
    assert_eq!(session.tui_mode(), CollaborationMode::Build);
    let plan_file = dir
        .join(".zcode/plans")
        .join(format!("plan-{}.md", session.session_id));
    assert_eq!(
        fs::read_to_string(plan_file).unwrap(),
        "1. Add the file\n2. Test it"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Typed feedback denies ExitPlanMode with the source `plan_approval_feedback`: the model reads
/// `The plan was not approved by the user.` and then the feedback as a user message in the
/// same turn; plan mode stays on and the feedback shows as the user's prompt does.
/// Pinned by lanes/t3/plan_review_probe.ts (`client feedback`, `settle feedback plan`).
#[test]
fn plan_feedback_reaches_the_model_as_a_user_message() {
    let dir = scratch("plan-feedback");
    let session = ChatSession::new(dir.to_str().unwrap());
    let driven = drive_in(
        &session,
        vec![
            tool_step("call_e", "EnterPlanMode", &json!({})),
            tool_step(
                "call_x",
                "ExitPlanMode",
                &json!({"plan": "1. Add the file\n2. Test it"}),
            ),
            answer_step("I will split step 2."),
        ],
        vec![Some(vec!["text:  Use smaller steps.", "return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(driven.statuses, ["Feedback sent; plan mode stays on."]);
    let third = request_messages(&driven.fetch, 2);
    let tool = third
        .iter()
        .position(|message| message["tool_call_id"] == "call_x")
        .expect("the result of ExitPlanMode");
    assert_eq!(
        message_text(&third[tool]),
        "The plan was not approved by the user."
    );
    assert_eq!(third[tool + 1]["role"], "user");
    assert_eq!(message_text(&third[tool + 1]), "Use smaller steps.");
    assert_eq!(session.tui_mode(), CollaborationMode::Plan);
    let rows = tool_rows(&driven.chat);
    // The broker trims the answer (`normalizePlanApprovalAnswer`). The feedback is the user's
    // message (the band below); the row says what the tool answered the model.
    assert_eq!(
        rows[1],
        (
            ToolPartStatus::Failed,
            Some("The plan was not approved by the user.".to_string())
        )
    );
    assert!(!dir.join(".zcode/plans").exists());
    // The feedback in the transcript once, on the user's band, after the denied row and before
    // the answer.
    let screen = paint_screen(&driven.chat, &Ui::default());
    let feedback = find(&screen, " Use smaller steps.");
    assert_eq!(
        screen
            .iter()
            .filter(|row| row.contains("Use smaller steps."))
            .count(),
        1,
        "{screen:#?}"
    );
    assert!(find(&screen, "The plan was not approved by the user.") < feedback);
    assert!(feedback < find(&screen, "I will split step 2."));
    let _ = fs::remove_dir_all(&dir);
}

/// Escape declines the plan: ExitPlanMode is denied without a reason, the call after it in the
/// same step is cancelled, and the turn ends without another request; plan mode stays on and the
/// next turn's history carries both results. Pinned by lanes/t3/plan_review_probe.ts
/// (`client decline`, `settle decline plan`, `batch after stop`).
#[test]
fn a_declined_plan_stops_the_turn_and_cancels_the_calls_after_it() {
    let dir = scratch("plan-decline");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("notes.txt"), "hello\n").unwrap();
    let session = ChatSession::new(dir.to_str().unwrap());
    let read = json!({"file_path": dir.join("notes.txt").to_str().unwrap()}).to_string();
    let two_calls = sse(&[
        choice(
            json!({"tool_calls": [
                {"index": 0, "id": "call_x", "type": "function", "function": {"name": "ExitPlanMode", "arguments": json!({"plan": "1. Read"}).to_string()}},
                {"index": 1, "id": "call_r", "type": "function", "function": {"name": "Read", "arguments": read}}
            ]}),
            None,
        ),
        choice(json!({}), Some("tool_calls")),
    ]);
    let driven = drive_in(
        &session,
        vec![tool_step("call_e", "EnterPlanMode", &json!({})), two_calls],
        vec![Some(vec!["escape"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(driven.fetch.requests().len(), 2);
    assert_eq!(driven.statuses, ["Plan declined; the turn stops."]);
    assert_eq!(
        tool_rows(&driven.chat),
        [
            (ToolPartStatus::Completed, None),
            (
                ToolPartStatus::Failed,
                Some("Permission denied for ExitPlanMode".to_string())
            ),
            (
                ToolPartStatus::Failed,
                Some(
                    "Tool cancelled because a previous tool result requested a turn stop."
                        .to_string()
                )
            ),
        ]
    );
    assert_eq!(session.tui_mode(), CollaborationMode::Plan);
    let history = serde_json::to_value(driven.chat.history_messages()).unwrap();
    let results: Vec<String> = history
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["role"] == "tool")
        .map(|message| {
            message["content"][0]["output"]["value"]
                .as_str()
                .unwrap_or("")
                .to_string()
        })
        .collect();
    assert_eq!(
        results[1..],
        [
            "Permission denied for ExitPlanMode",
            "Tool cancelled because a previous tool result requested a turn stop."
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}

/// ExitPlanMode outside plan mode is denied without a question (`mode.plan.exitOnly`).
#[test]
fn exit_plan_mode_outside_plan_mode_is_denied() {
    let dir = scratch("plan-exit-only");
    let driven = drive(
        &dir,
        vec![
            tool_step("call_x", "ExitPlanMode", &json!({"plan": "x"})),
            answer_step("Right."),
        ],
        Vec::new(),
    );
    assert!(driven.screens.is_empty());
    assert_eq!(
        tool_result(&driven.fetch, 1)["content"],
        json!("ExitPlanMode can only be used while plan mode is active")
    );
    let _ = fs::remove_dir_all(&dir);
}

/// In plan mode (Shift+Tab, `/mode plan`) the first request carries the full plan reminder in
/// front of the prompt, as ZCodium's request projection moves it; the screen shows `plan`.
#[test]
fn plan_mode_reminds_the_model_before_the_prompt() {
    let dir = scratch("plan-reminder");
    let session = ChatSession::new(dir.to_str().unwrap());
    session.set_mode(CollaborationMode::Plan);
    assert!(input_title(&session).contains(" Plan "));
    let driven = drive_in(&session, vec![answer_step("Exploring first.")], Vec::new());
    let messages = request_messages(&driven.fetch, 0);
    let reminder = message_text(&messages[messages.len() - 2]);
    assert!(
        reminder.starts_with("<system-reminder>\nPlan mode is active."),
        "{reminder}"
    );
    assert_eq!(message_text(messages.last().unwrap()), "write the file");
    let _ = fs::remove_dir_all(&dir);
}

/// TodoWrite runs without a question; the model reads the output's JSON, and the sidebar shows
/// the original's todo section (progress, six todos with their markers, `+1 more`).
#[test]
fn todo_write_fills_the_sidebar() {
    let dir = scratch("todo");
    let mut todos = vec![
        json!({"content": "Port the question panel and its keys to the Rust screen", "status": "in_progress", "priority": "high"}),
        json!({"content": "read the brief", "status": "completed", "priority": "medium"}),
    ];
    for index in 0..5 {
        todos.push(
            json!({"content": format!("step {index}"), "status": "pending", "priority": "low"}),
        );
    }
    let driven = drive(
        &dir,
        vec![
            tool_step("call_t", "TodoWrite", &json!({"todos": todos})),
            answer_step("Planned."),
        ],
        Vec::new(),
    );
    assert!(driven.screens.is_empty(), "TodoWrite does not ask");
    let content = tool_result(&driven.fetch, 1)["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(content.starts_with(r#"{"oldTodos":[],"todos":[{"content":"Port the question"#));
    assert!(
        content.ends_with(r#""summary":{"total":7,"pending":5,"inProgress":1,"completed":1}}"#)
    );
    assert_eq!(driven.chat.todos.len(), 7);
    let screen = paint_screen(&driven.chat, &Ui::default());
    let header = find(&screen, "\u{25bc} Todos");
    assert!(screen[header + 1].contains("Progress  1/7"));
    assert!(screen[header + 2].contains("[>] Port the question panel and its k..."));
    assert!(screen[header + 3].contains("[x] read the brief"));
    assert!(screen[header + 4].contains("[ ] step 0"));
    assert!(screen[header + 8].contains("+1 more"));
    let _ = fs::remove_dir_all(&dir);
}

/// The screen's real HTTP client port (the adapters' web fetch client over `zc_net`) with every
/// request sent to a local server instead of the public host: WebFetch keeps its rules for the
/// public URL (HTTPS upgrade, egress guard) and nothing leaves the machine.
struct Loopback {
    base: String,
    inner: Arc<dyn HttpClientPort>,
}

impl HttpClientPort for Loopback {
    fn request(
        &self,
        request: &HttpClientRequest,
        options: &HttpClientRunOptions,
        cancel: &CancelToken,
    ) -> Result<HttpClientResponse, HttpClientPortError> {
        let path = request
            .url
            .splitn(4, '/')
            .nth(3)
            .map_or_else(String::new, str::to_string);
        let mut local = request.clone();
        local.url = format!("{}/{path}", self.base);
        let mut response = self.inner.request(&local, options, cancel)?;
        response.url = request.url.clone();
        Ok(response)
    }
}

/// A local HTTP server that answers each of `connections` connections with `reply` and hands
/// back the request heads.
fn local_server(
    reply: &'static [u8],
    connections: usize,
) -> (String, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let mut heads = Vec::new();
        for _ in 0..connections {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0_u8; 1];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            heads.push(String::from_utf8_lossy(&head).into_owned());
            stream.write_all(reply).unwrap();
        }
        heads
    });
    (format!("http://{address}"), handle)
}

/// A non-streamed completion (WebFetch's processing request).
fn completion(text: &str) -> Canned {
    let body = json!({"id": "x", "object": "chat.completion", "created": 1, "model": "m", "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}});
    Canned::ok(&[("content-type", "application/json")], &body.to_string())
}

/// WebFetch end to end on the screen: the approval panel (it reaches the network), Allow once,
/// the page from a local server through `zc_net`, the processing request to the model with the
/// original's prompt, and the model's answer as the tool result.
#[test]
fn web_fetch_asks_fetches_a_local_page_and_answers_from_it() {
    zc_core::tool::handlers::webfetch::clear_web_fetch_cache_for_tests();
    let dir = scratch("webfetch");
    let (base, server) = local_server(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 49\r\nConnection: close\r\n\r\n<h1>Guide</h1><p>Install with make &amp; run.</p>",
        1,
    );
    let mut session = ChatSession::new(dir.to_str().unwrap());
    session.http_client = Arc::new(Loopback {
        base,
        inner: session.http_client.clone(),
    });
    let driven = drive_in(
        &session,
        vec![
            tool_step(
                "call_f",
                "WebFetch",
                &json!({"url": "http://docs.example.com/guide", "prompt": "How is it installed?"}),
            ),
            completion("With make, then run."),
            answer_step("It is installed with make."),
        ],
        vec![Some(vec!["up", "up", "return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    let head = server.join().unwrap().remove(0);
    assert!(head.starts_with("GET /guide HTTP/1.1\r\n"), "{head}");
    assert!(
        head.contains("ZCode-WebFetch/0.1 (+https://zcode.ai; coding-agent-cli)"),
        "{head}"
    );
    let screen = &driven.screens[0];
    find(screen, "Approval required: WebFetch");
    find(screen, "Tool has side effects and requires approval");
    // The processing request: one user message with the original's prompt over the page.
    let processing: Value =
        serde_json::from_str(driven.fetch.requests()[1].body.as_deref().unwrap()).unwrap();
    assert_eq!(processing["messages"].as_array().unwrap().len(), 1);
    assert!(processing.get("tools").is_none());
    let prompt = message_text(&processing["messages"][0]);
    assert!(
        prompt.starts_with(
            "\nWeb page content:\n---\n# Guide\nInstall with make & run.\n---\n\nHow is it installed?\n\nProvide a concise response based only on the content above."
        ),
        "{prompt}"
    );
    assert_eq!(
        tool_result(&driven.fetch, 2)["content"],
        json!("With make, then run.")
    );
    assert_eq!(tool_rows(&driven.chat), [(ToolPartStatus::Completed, None)]);
    let _ = fs::remove_dir_all(&dir);
}

/// ReadSessionContext on the screen: no session is saved, so every session, the current one
/// included, is not found; it runs without a question.
#[test]
fn read_session_context_finds_no_saved_session_on_the_screen() {
    let dir = scratch("read-session");
    let driven = drive(
        &dir,
        vec![
            tool_step(
                "call_s",
                "ReadSessionContext",
                &json!({"sessionId": "sess_abc", "query": "what was decided"}),
            ),
            tool_step(
                "call_t",
                "ReadSessionContext",
                &json!({"sessionId": "current", "query": "q", "strategy": "topic"}),
            ),
            answer_step("Nothing saved."),
        ],
        Vec::new(),
    );
    assert!(driven.screens.is_empty());
    assert_eq!(
        tool_result(&driven.fetch, 1)["content"],
        json!("Session sess_abc was not found.")
    );
    let current = tool_result(&driven.fetch, 2)["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        current.starts_with("Session sess_") && current.ends_with(" was not found."),
        "{current}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A local or private target is refused before any request: the model reads the original's
/// refusal (in yolo, so that no panel is involved).
#[test]
fn web_fetch_refuses_local_targets() {
    zc_core::tool::handlers::webfetch::clear_web_fetch_cache_for_tests();
    let dir = scratch("webfetch-local");
    let session = ChatSession::new(dir.to_str().unwrap());
    session.set_yolo(Some(true));
    let driven = drive_in(
        &session,
        vec![
            tool_step(
                "call_f",
                "WebFetch",
                &json!({"url": "http://127.0.0.1:9/x", "prompt": "x"}),
            ),
            tool_step(
                "call_g",
                "WebFetch",
                &json!({"url": "https://localhost/x", "prompt": "x"}),
            ),
            answer_step("Fine."),
        ],
        Vec::new(),
    );
    assert!(driven.screens.is_empty());
    assert_eq!(
        tool_result(&driven.fetch, 1)["content"],
        json!("WebFetch cannot access private or local IP addresses")
    );
    assert_eq!(
        tool_result(&driven.fetch, 2)["content"],
        json!("WebFetch requires a public hostname")
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Skill on the screen over a scratch home and project (never the user's skill directories):
/// the request prefix carries the listing as its own reminder between the system message and
/// the context reminder; a call loads the home's alpha with its directory variables replaced,
/// an unknown name fails with the adapter's text; no question is asked
/// (lanes/t3/skill_probe.ts, `listing alpha gamma`, `handler alpha`, `handler missing` lines).
#[test]
fn skill_lists_and_loads_the_skills_of_a_scratch_home() {
    let dir = scratch("skill");
    let root = dir.to_str().unwrap().to_string();
    for (path, content) in [
        (
            "home/.zcodium/skills/alpha/SKILL.md",
            "---\nname: alpha\ndescription: Formats the build report\nwhen_to_use: \"When the user asks for a build report\"\n---\n\n# Alpha\n\nRun the script in ${ZCODE_SKILL_DIR}/run.sh, then read ${CLAUDE_SKILL_DIR}/notes.md.\nKeep ${OTHER_DIR} as it is.\n",
        ),
        (
            "project/.zcode/skills/gamma/SKILL.md",
            "---\nname: 'gamma'\ndescription: |\n  Line one\n    indented two\nlicense: MIT\n---\n\nGamma body line.\n",
        ),
    ] {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, content).unwrap();
    }
    // The project walk stops at the scratch directory.
    fs::create_dir_all(dir.join(".git")).unwrap();
    let skills = NodeSkillAdapter::new(NodeSkillAdapterOptions {
        roots: SkillRootResolutionOptions {
            home_directory: Some(format!("{root}/home")),
            ..SkillRootResolutionOptions::default()
        },
        disabled_paths: Vec::new(),
    });
    let session = ChatSession::new(&format!("{root}/project")).with_skills(Arc::new(skills));
    let tools = ChatTools::new(session.clone());
    let prefix = request_prefix(PrefixInput {
        env_info: &session.env_info,
        model: "m",
        current_date: "2026-12-01",
        instructions: None,
        custom_system_prompt: None,
        tool_names: tools.names(),
        skills: session.skill_outcome.as_ref(),
    });
    let texts: Vec<String> = prefix
        .iter()
        .map(|message| match message {
            ModelMessage::System { content, .. } => format!("system {}", &content[..20]),
            ModelMessage::User {
                content: Content::Text(text),
                ..
            } => text.replace(&root, "<root>"),
            other => panic!("an unexpected prefix message {other:?}"),
        })
        .collect();
    assert_eq!(texts.len(), 3, "{texts:?}");
    assert_eq!(texts[0], "system You are ZCode, an in");
    assert_eq!(
        texts[1],
        "<system-reminder>\nThe following skills are available for use with the Skill tool:\n\n- alpha: Formats the build report - When the user asks for a build report (file: <root>/home/.zcodium/skills/alpha/SKILL.md)\n- gamma: Line one\n  indented two (file: <root>/project/.zcode/skills/gamma/SKILL.md)\n</system-reminder>"
    );
    assert!(texts[2].starts_with("<system-reminder>\nAs you answer the user's questions"));
    let driven = drive_in(
        &session,
        vec![
            tool_step("call_k", "Skill", &json!({"skill": "alpha"})),
            tool_step(
                "call_m",
                "Skill",
                &json!({"skill": "missing", "args": "--x"}),
            ),
            answer_step("Loaded."),
        ],
        Vec::new(),
    );
    assert!(driven.screens.is_empty());
    assert_eq!(
        tool_result(&driven.fetch, 1)["content"]
            .as_str()
            .unwrap()
            .replace(&root, "<root>"),
        "<skill_content name=\"alpha\">\n# Skill: alpha\n# Alpha\n\nRun the script in <root>/home/.zcodium/skills/alpha/run.sh, then read <root>/home/.zcodium/skills/alpha/notes.md.\nKeep ${OTHER_DIR} as it is.\nBase directory for this skill: <root>/home/.zcodium/skills/alpha\nRelative paths in this skill are relative to this base directory.\n</skill_content>"
    );
    assert_eq!(
        tool_result(&driven.fetch, 2)["content"],
        json!("Skill not found: missing")
    );
    let _ = fs::remove_dir_all(&dir);
}

/// The pids of the process group `pgid` that still live, from the process table (`pgrp`, the
/// fifth field of /proc/<pid>/stat; zombies do not count).
fn group_members(pgid: i64) -> Vec<i64> {
    let mut members = Vec::new();
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<i64>() else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        // After the command name in parentheses: state, ppid, pgrp, ...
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

/// Lane t2's R10, the coordinator's order: Escape and the screen's exit end every background
/// command the screen started. Per case two tasks run on after the turn (one
/// `run_in_background`, one moved to the background at its 300 ms time limit); the screen's
/// Escape action (`ChatSession::stop_background_tasks`, called by the key handler) or exit
/// action (`ChatSession::shut_down`, called when the screen leaves) runs, and every member of
/// both process groups is gone from the process table within 4 s.
#[test]
fn escape_and_exit_end_the_process_groups_of_background_commands() {
    for exit in [false, true] {
        let dir = scratch(if exit { "bg-exit" } else { "bg-escape" });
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
        let driven = drive_in(
            &session,
            vec![
                tool_step(
                    "call_a",
                    "Bash",
                    &json!({"command": "sleep 30", "run_in_background": true}),
                ),
                tool_step(
                    "call_b",
                    "Bash",
                    &json!({"command": "echo part; sleep 30", "timeout": 300}),
                ),
                answer_step("Both run on."),
            ],
            Vec::new(),
        );
        assert!(driven.screens.is_empty(), "yolo asks nothing");
        let execution = session.exec.execution.clone().unwrap();
        let mut groups = Vec::new();
        for request in [1, 2] {
            let content = tool_result(&driven.fetch, request)["content"]
                .as_str()
                .unwrap()
                .to_string();
            let rest = content
                .strip_prefix("Command running in background with ID: ")
                .unwrap_or_else(|| panic!("a background answer: {content}"));
            let id = &rest[..rest.find('.').unwrap_or(rest.len())];
            let snapshot = execution.get_background_task(id).unwrap().unwrap();
            let pgid = snapshot
                .pid
                .expect("the root shell leads the task's process group");
            assert!(!group_members(pgid).is_empty(), "group {pgid} of {id} runs");
            groups.push(pgid);
        }
        let stopped = if exit {
            session.shut_down()
        } else {
            session.stop_background_tasks()
        };
        assert_eq!(stopped.len(), 2, "exit={exit}");
        let deadline = Instant::now() + Duration::from_secs(4);
        for pgid in groups {
            while !group_members(pgid).is_empty() {
                assert!(
                    Instant::now() < deadline,
                    "exit={exit}: process group {pgid} survived: {:?}",
                    group_members(pgid)
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        // Escape leaves the port open for the next turn; the screen's exit closes it.
        assert!(session.stop_background_tasks().is_empty());
        session.shut_down();
        let _ = fs::remove_dir_all(&dir);
    }
}

/// Without a skill port (every session a test builds with `ChatSession::new`) the Skill tool
/// is still offered and fails as ZCodium's does without one (lanes/t3/skill_probe.ts,
/// `handler no port`); the prefix has no listing.
#[test]
fn skill_without_a_port_fails_as_the_original() {
    let dir = scratch("skill-off");
    let session = ChatSession::new(dir.to_str().unwrap());
    assert!(session.skill_outcome.is_none());
    let driven = drive_in(
        &session,
        vec![
            tool_step("call_k", "Skill", &json!({"skill": "alpha"})),
            answer_step("No skills."),
        ],
        Vec::new(),
    );
    assert_eq!(
        tool_result(&driven.fetch, 1)["content"],
        json!("SkillPort is not configured for Skill tool")
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A subagent's question goes to the parent turn's approval panel (the original's broker hands
/// it to the current turn's handler, lanes/t3/agent_probe.ts scenario A); the panel names the
/// child that asks (the coordinator's D1, a deviation: the original's panel does not). The
/// user declines, so no command runs; the child reads `Denied in TUI`, answers, and the parent
/// reads the child's answer.
#[test]
fn a_childs_bash_call_asks_on_the_parent_panel_with_its_origin() {
    let dir = scratch("child-asks");
    let driven = drive(
        &dir,
        vec![
            tool_step(
                "call_agent",
                "Agent",
                &json!({"description": "Make a file", "prompt": "Create the file made-by-child, then report.", "subagent_type": "general-purpose"}),
            ),
            bash_step("child_1", "touch made-by-child"),
            answer_step("I was not allowed to."),
            answer_step("Done."),
        ],
        vec![Some(vec!["escape"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(driven.fetch.requests().len(), 4);
    assert!(!dir.join("made-by-child").exists());
    let panel = &driven.screens[0];
    let origin = find(panel, "Agent general-purpose: Make a file");
    let command = find(panel, "touch made-by-child");
    assert!(origin < command, "the origin row leads the panel");
    assert_eq!(driven.statuses, ["Permission denied for Bash."]);
    // The child's second request carries the denial; the parent's second the child's answer.
    assert_eq!(
        tool_result(&driven.fetch, 2)["content"],
        json!("Denied in TUI")
    );
    let parent = tool_result(&driven.fetch, 3);
    let content = parent["content"].as_str().unwrap_or_default();
    assert!(
        content.starts_with("I was not allowed to.\nagentId: agent_"),
        "{content}"
    );
    // The endpoint reported no usage: no `subagent_tokens` line, as the original.
    assert!(
        content.contains("\n<usage>tool_uses: 1\nduration_ms: "),
        "{content}"
    );
    // The main transcript holds the Agent row alone.
    assert_eq!(tool_rows(&driven.chat), [(ToolPartStatus::Completed, None)]);
    let _ = fs::remove_dir_all(&dir);
}
