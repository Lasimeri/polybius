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

/// (lane t18 run 10) A session as `ChatSession::new` builds it, with its command output,
/// temporary files and subagent output under this test binary's scratch directory instead of
/// directories derived from HOME (`ChatSession::new_with_exec_options`).
fn scratch_session(working_directory: &str) -> ChatSession {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("session-roots-approval-{}", std::process::id()));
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
    let session = scratch_session(dir.to_str().unwrap());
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
    let session = scratch_session(dir.to_str().unwrap());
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
    let session = scratch_session(dir.to_str().unwrap());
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

/// The user's order of 2026-12-01: "Always allow in this project" survives a restart (lane t2's
/// project rule row): a second session object on the same database and directory runs Bash
/// without the panel, a dangerous command still asks, another directory asks, `/permissions
/// remove Bash` takes it back (also after a restart); without saving nothing is stored.
#[test]
fn always_allow_in_this_project_survives_a_restart_and_can_be_taken_back() {
    use polybius::chat::permissions_command;
    use polybius::chat_store::ScreenStore;
    let dir = scratch("grant-stored");
    let (project, other) = (dir.join("project"), dir.join("other"));
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&other).unwrap();
    let db = dir.join("sessions.sqlite").display().to_string();
    let session_in = |directory: &Path| {
        scratch_session(directory.to_str().unwrap()).with_store(ScreenStore::open(&db).unwrap())
    };
    let first = session_in(&project);
    assert_eq!(
        permissions_command("", &first),
        "No tool is allowed in this project without asking."
    );
    let driven = drive_in(
        &first,
        vec![
            bash_step("call_1", "echo one > one.txt"),
            answer_step("Done."),
        ],
        vec![Some(vec!["up", "return"])],
    );
    assert_eq!(driven.screens.len(), 1);
    assert_eq!(
        driven.statuses,
        ["Permission approved for this project for Bash."]
    );

    // A restart: the stored rule is the new session's; Bash runs without the panel, the
    // dangerous command asks once (and is denied).
    let second = session_in(&project);
    assert_eq!(
        permissions_command("", &second),
        "Allowed in this project without asking (dangerous commands still ask): Bash. \
         /permissions remove <tool> takes one back."
    );
    let driven = drive_in(
        &second,
        vec![
            bash_step("call_2", "echo two > two.txt"),
            bash_step("call_3", "rm -rf one.txt"),
            answer_step("Done."),
        ],
        vec![Some(vec!["return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(driven.screens.len(), 1);
    find(
        &driven.screens[0],
        "Dangerous command requires your approval for this",
    );
    assert_eq!(
        fs::read_to_string(project.join("two.txt")).unwrap(),
        "two\n"
    );
    assert!(
        project.join("one.txt").exists(),
        "the denied rm did not run"
    );

    // Another project still asks.
    let driven = drive_in(
        &session_in(&other),
        vec![bash_step("call_4", "echo x > x.txt"), answer_step("Done.")],
        vec![Some(vec!["return"])],
    );
    assert_eq!(driven.screens.len(), 1);

    // Taken back: it asks again in this session and after a restart.
    assert_eq!(
        permissions_command("remove Bash", &second),
        "Removed Bash: it asks again in this project."
    );
    assert_eq!(
        permissions_command("remove Bash", &second),
        "Bash is not allowed in this project."
    );
    for session in [second.clone(), session_in(&project)] {
        let driven = drive_in(
            &session,
            vec![
                bash_step("call_5", "echo five > five.txt"),
                answer_step("Done."),
            ],
            vec![Some(vec!["return"])],
        );
        assert_eq!(driven.screens.len(), 1);
    }

    // Saving off: the grant lasts for the run, nothing is stored.
    let unsaved = scratch_session(project.to_str().unwrap());
    drive_in(
        &unsaved,
        vec![
            bash_step("call_6", "echo six > six.txt"),
            answer_step("Done."),
        ],
        vec![Some(vec!["up", "return"])],
    );
    assert_eq!(
        permissions_command("", &unsaved),
        "Allowed in this project without asking (dangerous commands still ask): Bash. \
         /permissions remove <tool> takes one back. Saving is off: grants last for this run only."
    );
    assert_eq!(
        permissions_command("", &session_in(&project)),
        "No tool is allowed in this project without asking."
    );
    assert_eq!(
        permissions_command("forget Bash", &unsaved),
        "Usage: /permissions, or /permissions remove <tool>"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Guarded mode (the user's "yolo"): commands run without the panel; a dangerous one asks once
/// (Allow once, Deny); yolo mode asks for nothing at all.
#[test]
fn guarded_mode_asks_only_before_dangerous_commands_and_yolo_never_asks() {
    let dir = scratch("guarded");
    let session = scratch_session(dir.to_str().unwrap());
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
    let session = scratch_session(dir.to_str().unwrap());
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
    let session = scratch_session(dir.to_str().unwrap());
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
    // Ruling R-ROOT-1: the approved plan is written under `.polybius/plans` (the original
    // writes `.zcode/plans`), and nothing is created under `.zcode`.
    assert!(!dir.join(".zcode").exists());
    let plan_file = dir
        .join(".polybius/plans")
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
    let session = scratch_session(dir.to_str().unwrap());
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
    let session = scratch_session(dir.to_str().unwrap());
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
    let session = scratch_session(dir.to_str().unwrap());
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
    let mut session = scratch_session(dir.to_str().unwrap());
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
    let session = scratch_session(dir.to_str().unwrap());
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
            "home/.polybius/skills/alpha/SKILL.md",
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
    let session = scratch_session(&format!("{root}/project")).with_skills(Arc::new(skills));
    let tools = ChatTools::new(session.clone());
    let prefix = request_prefix(PrefixInput {
        env_info: &session.env_info,
        provider_id: None,
        model: "m",
        current_date: "2026-12-01",
        instructions: None,
        custom_system_prompt: None,
        tool_names: tools.names(),
        skills: session.skill_outcome.as_ref(),
    });
    // As the request carries it: the builder's three system messages are one there.
    let texts: Vec<String> = polybius::chat_agent::merge_leading_system_messages(prefix)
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
        "<system-reminder>\nThe following skills are available for use with the Skill tool:\n\n- alpha: Formats the build report - When the user asks for a build report (file: <root>/home/.polybius/skills/alpha/SKILL.md)\n- gamma: Line one\n  indented two (file: <root>/project/.zcode/skills/gamma/SKILL.md)\n</system-reminder>"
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
        "<skill_content name=\"alpha\">\n# Skill: alpha\n# Alpha\n\nRun the script in <root>/home/.polybius/skills/alpha/run.sh, then read <root>/home/.polybius/skills/alpha/notes.md.\nKeep ${OTHER_DIR} as it is.\nBase directory for this skill: <root>/home/.polybius/skills/alpha\nRelative paths in this skill are relative to this base directory.\n</skill_content>"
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
        let mut session = scratch_session(workspace.to_str().unwrap());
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
    let session = scratch_session(dir.to_str().unwrap());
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

/// BRIEF-18 part 1: `permissionMode: bypassPermissions` counts only in a user profile. The
/// project's `shared` (it replaces the user's `shared`) is stripped of it: its child's command
/// asks on the parent's panel, in build mode; the user's `yolo-agent` runs its command without
/// a question. Pinned by lanes/t3/profile_probe.ts: `P.shared.permissions` [{"tool":"Bash",
/// "mode":"build"}], `P.yolo-agent.permissions` [], both files made, both children read
/// `(Bash completed with no output)`.
#[test]
fn a_project_profiles_bypass_is_stripped_and_its_child_asks() {
    let dir = fs::canonicalize(scratch("profile-bypass")).unwrap();
    let md = |front: &str, body: &str| format!("---\n{front}\n---\n{body}");
    let user = dir.join("storage/agents");
    let project = dir.join(".zcode/agents");
    fs::create_dir_all(&user).unwrap();
    fs::create_dir_all(&project).unwrap();
    for (path, content) in [
        (
            user.join("u-yolo.md"),
            md(
                "name: yolo-agent\ndescription: Runs freely.\npermissionMode: bypassPermissions\ntools: Bash",
                "MARK:yolo",
            ),
        ),
        (
            user.join("u-dup.md"),
            md(
                "name: shared\ndescription: From the user.",
                "MARK:shareduser",
            ),
        ),
        (
            project.join("p-dup.md"),
            md(
                "name: shared\ndescription: From the project.\npermissionMode: bypassPermissions\ntools: Bash",
                "MARK:sharedproject",
            ),
        ),
    ] {
        fs::write(path, content).unwrap();
    }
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
    let mut session = scratch_session(dir.to_str().unwrap())
        .with_exec_options(move || options.clone())
        .with_agent_profiles(dir.join("storage"));
    session.agent_output_root = dir.join("agents").display().to_string();
    let agent = |id: &str, kind: &str| {
        tool_step(
            id,
            "Agent",
            &json!({"description": format!("Run {kind}"), "prompt": format!("Do the {kind} work."), "subagent_type": kind}),
        )
    };
    let driven = drive_in(
        &session,
        vec![
            agent("call_shared", "shared"),
            bash_step("c_sharedproject", "touch made-by-sharedproject"),
            answer_step("child sharedproject done"),
            agent("call_yolo", "yolo-agent"),
            bash_step("c_yolo", "touch made-by-yolo"),
            answer_step("child yolo done"),
            answer_step("parent done"),
        ],
        // Allow once: the only question of the turn.
        vec![Some(vec!["up", "up", "return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(driven.fetch.requests().len(), 7);
    assert_eq!(driven.screens.len(), 1, "one question in all");
    let panel = &driven.screens[0];
    let origin = find(panel, "Agent shared: Run shared");
    let command = find(panel, "touch made-by-sharedproject");
    assert!(origin < command, "the origin row leads the panel");
    // The project's profile ran (its prompt), in build mode, with Bash alone.
    let child = &driven.fetch.requests()[1];
    let body: Value = serde_json::from_str(child.body.as_deref().unwrap()).unwrap();
    let system = body["messages"][0]["content"].as_str().unwrap_or_default();
    assert!(
        system.contains("\nMARK:sharedproject\n\nNotes:\n"),
        "{system}"
    );
    assert_eq!(session.tui_mode(), CollaborationMode::Build);
    assert_eq!(
        tool_result(&driven.fetch, 2)["content"],
        json!("(Bash completed with no output)")
    );
    assert_eq!(
        tool_result(&driven.fetch, 5)["content"],
        json!("(Bash completed with no output)")
    );
    assert!(dir.join("made-by-sharedproject").exists());
    assert!(dir.join("made-by-yolo").exists());
    assert!(
        session
            .background_agents
            .wait_for_threads(Duration::from_secs(5))
    );
    session.shut_down();
    let _ = fs::remove_dir_all(&dir);
}

/// R26: MCP on the screen against a stand-in stdio server (POSIX sh, written into the test's
/// scratch directory) declared in a scratch HOME's `.polybius/cli/config.json`; the servers
/// inherit the scratch HOME and PATH only, the workspace has its own `.git` (no project file
/// above it is read). Every test ends with no server process left: the process table, by the
/// process group each stand-in logs (it is its group's leader).
mod mcp {
    use super::*;
    use polybius::chat::{permissions_command, session_command};
    use polybius::chat_store::ScreenStore;
    use zc_adapters::mcp::process_tree::process_table;
    use zc_contracts::interfaces::mcp_port::McpServerStatusKind;
    use zc_shared::runtime_env::EnvRecord;

    /// The stand-in (argument `<log>`): `initialize`, `tools/list` (`echo`, read-only, and
    /// `slow`, which answers after `seconds` from a subshell so that the server reads on),
    /// `tools/call`, `ping`. It logs `<pid>\tspawn`, every line it reads and `slow-finished`.
    const STAND_IN: &str = r#"log="$1"
note() { printf '%s\t%s\n' "$$" "$1" >> "$log"; }
send() { printf '%s\n' "$1"; }
note "spawn"
while IFS= read -r line; do
  note "recv $line"
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\)}$/\1/p')
  method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
  result() { send '{"jsonrpc":"2.0","id":'"$id"',"result":'"$1"'}'; }
  case "$method" in
    initialize) result '{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"stand-in","version":"0.0.1"}}' ;;
    tools/list) result '{"tools":[{"name":"echo","description":"Echoes the text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}},"annotations":{"readOnlyHint":true}},{"name":"slow","description":"Answers after seconds.","inputSchema":{"type":"object","properties":{"seconds":{"type":"number"}}}}]}' ;;
    tools/call)
      name=$(printf '%s' "$line" | sed -n 's/.*"params":{"name":"\([^"]*\)".*/\1/p')
      case "$name" in
        echo) text=$(printf '%s' "$line" | sed -n 's/.*"arguments":{"text":"\([^"]*\)".*/\1/p')
              result '{"content":[{"type":"text","text":"echo: '"$text"'"}]}' ;;
        slow) seconds=$(printf '%s' "$line" | sed -n 's/.*"arguments":{"seconds":\([0-9][0-9]*\)}.*/\1/p')
              ( sleep "$seconds"; note "slow-finished"; result '{"content":[{"type":"text","text":"slept"}]}' ) & ;;
      esac ;;
    ping) result '{}' ;;
  esac
done
"#;

    /// A scratch tree: `home/` (the scratch HOME), `work/.git` (the session's directory), the
    /// stand-in and its log.
    struct Stand {
        root: PathBuf,
        home: PathBuf,
        work: PathBuf,
        log: PathBuf,
    }

    fn stand(name: &str) -> Stand {
        let root = scratch(&format!("mcp-{name}"));
        let home = root.join("home");
        let work = root.join("work");
        fs::create_dir_all(home.join(".polybius/cli")).unwrap();
        fs::create_dir_all(work.join(".git")).unwrap();
        fs::write(root.join("server.sh"), STAND_IN).unwrap();
        let log = root.join("server.log");
        fs::write(&log, "").unwrap();
        Stand {
            root,
            home,
            work,
            log,
        }
    }

    impl Stand {
        /// The stand-in's declaration, with `extra` keys (`timeoutMs`).
        fn server(&self, extra: Value) -> Value {
            let mut server = json!({
                "command": "sh",
                "args": [
                    self.root.join("server.sh").display().to_string(),
                    self.log.display().to_string()
                ]
            });
            for (key, value) in extra.as_object().unwrap() {
                server[key] = value.clone();
            }
            server
        }

        /// Writes the user file of the scratch HOME with `servers`.
        fn declare(&self, servers: Value) {
            fs::write(
                self.home.join(".polybius/cli/config.json"),
                json!({"mcp": {"servers": servers}}).to_string(),
            )
            .unwrap();
        }

        /// The environment the servers inherit: PATH and the scratch HOME.
        fn env(&self) -> EnvRecord {
            std::env::vars()
                .filter(|(key, _)| key == "PATH")
                .chain([("HOME".to_string(), self.home.display().to_string())])
                .collect()
        }

        /// `session` with MCP turned on from the configuration of the scratch HOME and the
        /// session's directory, as the screen loads it (lane t2's request: `start_mcp_from`).
        fn start(&self, mut session: ChatSession) -> ChatSession {
            let options = polybius::chat::parse_args(&[], |_| None).unwrap();
            let config =
                polybius::chat_config::ScreenConfig::load(&polybius::chat::screen_config_inputs(
                    &options,
                    &self.home.display().to_string(),
                    &session.working_directory,
                    self.env().into_iter().collect(),
                ));
            assert_eq!(
                session.start_mcp_from(std::sync::Arc::new(config), self.env()),
                Vec::<String>::new()
            );
            session
        }

        fn session(&self) -> ChatSession {
            self.start(scratch_session(self.work.to_str().unwrap()))
        }

        fn log_text(&self) -> String {
            fs::read_to_string(&self.log).unwrap_or_default()
        }

        /// The process groups of every stand-in started so far.
        fn groups(&self) -> Vec<i32> {
            self.log_text()
                .lines()
                .filter(|line| line.ends_with("\tspawn"))
                .filter_map(|line| line.split('\t').next()?.parse().ok())
                .collect()
        }

        /// Waits up to 10 s for a log line holding `needle`.
        fn wait_for(&self, needle: &str) -> String {
            let started = Instant::now();
            loop {
                if let Some(line) = self.log_text().lines().find(|line| line.contains(needle)) {
                    return line.to_string();
                }
                assert!(
                    started.elapsed() < Duration::from_secs(10),
                    "no {needle:?} in the log:\n{}",
                    self.log_text()
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        /// The screen leaves: the session shuts down and no server process is left.
        fn finish(&self, session: &ChatSession) {
            let groups = self.groups();
            assert!(!groups.is_empty(), "a server was started");
            session.shut_down();
            assert_eq!(living(&groups), 0, "no server process is left");
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// The members of `groups` that still run (zombies excluded).
    fn living(groups: &[i32]) -> usize {
        process_table()
            .iter()
            .filter(|row| groups.contains(&row.pgid) && !row.zombie)
            .count()
    }

    /// The tools of request `index` as the model got them.
    fn offered(fetch: &CannedFetch, index: usize) -> Vec<Value> {
        let body: Value =
            serde_json::from_str(fetch.requests()[index].body.as_deref().unwrap()).unwrap();
        body["tools"].as_array().unwrap().clone()
    }

    fn names(tools: &[Value]) -> Vec<String> {
        tools
            .iter()
            .map(|tool| tool["function"]["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// A call that asks: the original's panel for the MCP tool, "Allow once" runs it, the next
    /// request carries the server's text as the result; the tools come after every built-in tool
    /// in the server's order, with the server's description and input schema.
    #[test]
    fn an_mcp_call_asks_then_runs_and_the_next_request_reads_its_result() {
        let s = stand("asks");
        s.declare(json!({"mine": s.server(json!({}))}));
        let session = s.session();
        let driven = drive_in(
            &session,
            vec![
                tool_step("call_1", "mcp__mine__echo", &json!({"text": "hi"})),
                answer_step("Done."),
            ],
            vec![Some(vec!["up", "up", "return"])],
        );
        assert_eq!(driven.end, TurnEnd::Complete);
        assert_eq!(
            driven.statuses,
            ["Permission approved for mcp__mine__echo."]
        );
        let screen = &driven.screens[0];
        let top = find(screen, "Approval required: mcp__mine__echo");
        assert!(screen[top + 2].contains("Tool has side effects and requires approval"));
        find(screen, "  Always allow in this project");
        assert_eq!(tool_result(&driven.fetch, 1)["content"], json!("echo: hi"));
        assert_eq!(tool_rows(&driven.chat), [(ToolPartStatus::Completed, None)]);
        let tools = offered(&driven.fetch, 0);
        let offered_names = names(&tools);
        assert_eq!(
            offered_names[offered_names.len() - 2..],
            ["mcp__mine__echo", "mcp__mine__slow"]
        );
        assert!(
            offered_names[..offered_names.len() - 2]
                .iter()
                .all(|name| !name.starts_with("mcp__"))
        );
        let echo = &tools[tools.len() - 2]["function"];
        assert_eq!(echo["description"], json!("Echoes the text back."));
        assert_eq!(
            echo["parameters"],
            json!({"type": "object", "properties": {"text": {"type": "string"}}})
        );
        assert_eq!(s.log_text().matches("\"method\":\"tools/call\"").count(), 1);
        s.finish(&session);
    }

    /// The screen's yolo switch (guarded mode) runs MCP tools without the panel; the part keeps
    /// the tool's `display` and the MCP result's `serialization` (D6).
    #[test]
    fn yolo_runs_an_mcp_tool_unasked_and_the_part_keeps_its_display() {
        use zc_core::tool::types::ExecutableToolCall;
        let s = stand("yolo");
        s.declare(json!({"mine": s.server(json!({}))}));
        let session = s.session();
        session.set_mode(CollaborationMode::Guarded);
        let driven = drive_in(
            &session,
            vec![
                tool_step("call_1", "mcp__mine__echo", &json!({"text": "unasked"})),
                answer_step("Done."),
            ],
            Vec::new(),
        );
        assert_eq!(driven.end, TurnEnd::Complete);
        assert!(driven.screens.is_empty());
        assert_eq!(
            tool_result(&driven.fetch, 1)["content"],
            json!("echo: unasked")
        );
        // The turn registered the tools; a call through the same session's tools has the
        // saved fields.
        let mut tools = ChatTools::new(session.clone());
        for entry in session.mcp.as_ref().unwrap().tool_entries() {
            tools.register(entry);
        }
        let outcome = tools.execute(
            &ExecutableToolCall {
                model_call_wrapper: None,
                id: "call_2".to_string(),
                name: "mcp__mine__echo".to_string(),
                input: json!({"text": "hi"}),
            },
            &CancelToken::new(),
            None,
        );
        assert!(outcome.execution.success);
        assert_eq!(
            outcome.fields.display,
            Some(
                json!({"kind": "mcp_tool", "serverName": "mine", "toolName": "echo", "description": "Echoes the text back."})
            )
        );
        assert_eq!(
            outcome.fields.serialization,
            Some(
                json!({"truncated": false, "originalBytes": 8, "returnedBytes": 8, "budgetStrategy": "truncate"})
            )
        );
        s.finish(&session);
    }

    /// "Always allow in this project" on an MCP tool stores a rule for that one tool: after a
    /// restart (a second session object on the same database) it runs without the panel, the
    /// server's other tool still asks.
    #[test]
    fn always_allow_on_an_mcp_tool_is_stored_for_that_tool_only() {
        let s = stand("grant");
        s.declare(json!({"mine": s.server(json!({}))}));
        let db = s.root.join("sessions.sqlite").display().to_string();
        let session_in = || {
            s.start(
                scratch_session(s.work.to_str().unwrap())
                    .with_store(ScreenStore::open(&db).unwrap()),
            )
        };
        let first = session_in();
        let driven = drive_in(
            &first,
            vec![
                tool_step("call_1", "mcp__mine__echo", &json!({"text": "one"})),
                answer_step("Done."),
            ],
            vec![Some(vec!["up", "return"])],
        );
        // The panel's scope row, wrapped after "this".
        find(
            &driven.screens[0],
            "Always allow grants: every mcp__mine__echo call in this",
        );
        assert_eq!(
            driven.statuses,
            ["Permission approved for this project for mcp__mine__echo."]
        );
        let first_groups = s.groups();
        first.shut_down();
        assert_eq!(living(&first_groups), 0);

        let second = session_in();
        assert_eq!(
            permissions_command("", &second),
            "Allowed in this project without asking (dangerous commands still ask): \
             mcp__mine__echo. /permissions remove <tool> takes one back."
        );
        let driven = drive_in(
            &second,
            vec![
                tool_step("call_2", "mcp__mine__echo", &json!({"text": "two"})),
                tool_step("call_3", "mcp__mine__slow", &json!({"seconds": 0})),
                answer_step("Done."),
            ],
            vec![Some(vec!["return"])],
        );
        assert_eq!(driven.end, TurnEnd::Complete);
        assert_eq!(driven.screens.len(), 1, "only the other tool asks");
        find(&driven.screens[0], "Approval required: mcp__mine__slow");
        assert_eq!(driven.statuses, ["Permission denied for mcp__mine__slow."]);
        assert_eq!(tool_result(&driven.fetch, 1)["content"], json!("echo: two"));
        assert_eq!(
            s.log_text().matches("\"name\":\"slow\"").count(),
            0,
            "the denied call never reached the server"
        );
        s.finish(&second);
    }

    /// A call that outlives the server's `timeoutMs` (1,200 ms; the tool answers after 3 s).
    fn timed_out_call(name: &str) -> (Stand, ChatSession, Driven) {
        let s = stand(name);
        s.declare(json!({"mine": s.server(json!({"timeoutMs": 1200}))}));
        let session = s.session();
        session.set_mode(CollaborationMode::Guarded);
        let driven = drive_in(
            &session,
            vec![
                tool_step("call_1", "mcp__mine__slow", &json!({"seconds": 3})),
                answer_step("Done."),
            ],
            Vec::new(),
        );
        (s, session, driven)
    }

    /// A call that outlives its timeout: the call fails, the model reads the failure as the
    /// call's result, the server gets `notifications/cancelled` before the tool answered and
    /// keeps running. (Which text the model reads is the next test's.)
    #[test]
    fn a_call_that_outlives_its_timeout_fails_and_cancels_on_the_server() {
        let (s, session, driven) = timed_out_call("timeout");
        assert_eq!(driven.end, TurnEnd::Complete);
        let rows = tool_rows(&driven.chat);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, ToolPartStatus::Failed);
        let error = rows[0].1.clone().expect("the row's error");
        assert_eq!(tool_result(&driven.fetch, 1)["content"], json!(error));
        let cancelled = s.wait_for("notifications/cancelled");
        assert!(cancelled.contains("\"requestId\":"), "{cancelled}");
        let log = s.log_text();
        let at = log.find("notifications/cancelled").unwrap();
        assert!(
            log.find("slow-finished")
                .is_none_or(|finished| at < finished),
            "{log}"
        );
        let status = session.mcp.as_ref().unwrap().status();
        assert_eq!(status[0].1.status, McpServerStatusKind::Connected);
        s.finish(&session);
    }

    /// The original's text for that timeout (lanes/t2/mcp_probe.ts T2: the executor's timer is
    /// set before the SDK's request timer and fires first): the model reads `Tool execution
    /// timed out after 1200ms`, the server gets it as the cancellation's reason (R-MCP-1, closed
    /// by lane t2: the executor's timer wins the race).
    #[test]
    fn a_call_that_outlives_its_timeout_reads_the_executors_text() {
        let (s, session, driven) = timed_out_call("timeout-text");
        assert_eq!(
            tool_result(&driven.fetch, 1)["content"],
            json!("Tool execution timed out after 1200ms")
        );
        let cancelled = s.wait_for("notifications/cancelled");
        assert!(
            cancelled.contains("\"reason\":\"Error: Tool execution timed out after 1200ms\""),
            "{cancelled}"
        );
        s.finish(&session);
    }

    /// A server that cannot start: the turn still runs with the other server's tools, the
    /// sidebar's MCP section shows the failure with its error.
    #[test]
    fn a_server_that_fails_at_start_is_shown_and_the_turn_runs() {
        let s = stand("failed");
        let missing = s.root.join("no-such-program").display().to_string();
        s.declare(json!({"mine": s.server(json!({})), "gone": {"command": missing}}));
        let session = s.session();
        session.set_mode(CollaborationMode::Guarded);
        let driven = drive_in(
            &session,
            vec![
                tool_step("call_1", "mcp__mine__echo", &json!({"text": "still"})),
                answer_step("Done."),
            ],
            Vec::new(),
        );
        assert_eq!(driven.end, TurnEnd::Complete);
        assert_eq!(
            tool_result(&driven.fetch, 1)["content"],
            json!("echo: still")
        );
        assert!(
            names(&offered(&driven.fetch, 0))
                .iter()
                .all(|name| !name.starts_with("mcp__gone"))
        );
        let ui = Ui {
            mcp: session.mcp.as_ref().unwrap().sidebar_lines(),
            ..Ui::default()
        };
        let screen = paint_screen(&driven.chat, &ui);
        let header = find(&screen, "\u{25bc} MCP");
        assert!(screen[header + 1].contains("Servers   1/2 connected"));
        assert!(screen[header + 2].contains("failed       gone stdio 0 tools"));
        assert!(screen[header + 3].contains("ENOENT: no such file or directory"));
        assert!(screen[header + 4].contains("connected    mine stdio 2 tools"));
        s.finish(&session);
    }

    /// Escape during a slow call: the call ends with the original's cancellation text, the
    /// server gets `notifications/cancelled` and keeps running, and the next turn's request
    /// carries the cancellation as the call's result.
    #[test]
    fn escape_cancels_an_mcp_call_and_the_server_keeps_running() {
        let s = stand("escape");
        s.declare(json!({"mine": s.server(json!({}))}));
        let session = s.session();
        session.set_mode(CollaborationMode::Guarded);
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let run =
            |chat: &mut Conversation, prompt: &str, steps: Vec<Canned>, cancel_on: Option<&str>| {
                let fetch = CannedFetch::new(steps);
                let shared: SharedFetch = fetch.clone();
                let (tx, rx) = mailbox();
                let (turn, messages) = chat.begin_turn(prompt, &[]);
                let cancel = CancelToken::new();
                let spec = TurnSpec {
                    turn,
                    endpoint: Endpoint::new("http://127.0.0.1:9/v1", None),
                    model: "m".to_string(),
                    sampling: Sampling::default(),
                    live_stats: false,
                    messages,
                    tools: ChatTools::new(session.clone()),
                    fetch: Some(shared),
                    cancel: cancel.clone(),
                    tx,
                };
                let worker = std::thread::spawn(move || run_turn(spec));
                let started = Instant::now();
                loop {
                    let mut idle = true;
                    while let Some(event) = rx.try_recv() {
                        idle = false;
                        chat.apply(event);
                    }
                    if let Some(needle) = cancel_on
                        && !cancel.is_cancelled()
                        && s.log_text().contains(needle)
                    {
                        cancel.cancel(CancelReason::User);
                    }
                    if idle && worker.is_finished() {
                        break;
                    }
                    assert!(started.elapsed() < Duration::from_secs(10), "the turn ends");
                    std::thread::sleep(Duration::from_millis(2));
                }
                let end = worker.join().unwrap();
                while let Some(event) = rx.try_recv() {
                    chat.apply(event);
                }
                (end, fetch)
            };
        let (end, _) = run(
            &mut chat,
            "wait",
            vec![
                tool_step("call_1", "mcp__mine__slow", &json!({"seconds": 5})),
                answer_step("never sent"),
            ],
            Some("\"name\":\"slow\""),
        );
        assert_eq!(end, TurnEnd::Stopped);
        assert_eq!(
            tool_rows(&chat),
            [(
                ToolPartStatus::Failed,
                Some("MCP tool mcp__mine__slow was cancelled".to_string())
            )]
        );
        let cancelled = s.wait_for("notifications/cancelled");
        assert!(cancelled.contains("\"requestId\":"), "{cancelled}");
        assert!(!s.log_text().contains("slow-finished"));
        assert!(living(&s.groups()) >= 1, "the server keeps running");
        let status = session.mcp.as_ref().unwrap().status();
        assert_eq!(status[0].1.status, McpServerStatusKind::Connected);

        let (end, fetch) = run(&mut chat, "again", vec![answer_step("Fine.")], None);
        assert_eq!(end, TurnEnd::Complete);
        let body: Value =
            serde_json::from_str(fetch.requests()[0].body.as_deref().unwrap()).unwrap();
        let result = body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["role"] == "tool" && message["tool_call_id"] == "call_1")
            .expect("the cancelled call's result");
        assert_eq!(
            result["content"],
            json!("MCP tool mcp__mine__slow was cancelled")
        );
        s.finish(&session);
    }

    /// `/new` closes the session's servers (the kill sequence, nothing left of them) and the new
    /// session starts them again; leaving the screen closes those.
    #[test]
    fn a_new_session_restarts_the_servers_and_leaving_stops_them() {
        let s = stand("new");
        s.declare(json!({"mine": s.server(json!({}))}));
        let mut session = s.session();
        session
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        let before = s.groups();
        assert_eq!(before.len(), 1);
        assert!(living(&before) >= 1);
        let mut chat = Conversation::new(Some("m".to_string()), None);
        assert!(session_command("/new", "", &mut chat, &mut session, None));
        assert_eq!(living(&before), 0, "the first session's server is gone");
        session
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        let after = s.groups();
        assert_eq!(after.len(), 2, "the new session started its own");
        assert_eq!(
            session.mcp.as_ref().unwrap().status()[0].1.status,
            McpServerStatusKind::Connected
        );
        s.finish(&session);
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            mods: Mods::NONE,
        }
    }

    /// Presses `codes` on the open MCP server question; returns the notice of the answer.
    fn answer(session: &ChatSession, codes: &[KeyCode]) -> String {
        let mut choice = polybius::chat_approval::MCP_QUESTION_DEFAULT;
        let mut notice = None;
        for code in codes {
            let step = polybius::chat::mcp_question_key(session, &key(*code), &mut choice)
                .expect("a question is open");
            notice = notice.or(step);
        }
        notice.expect("the keys answered the question")
    }

    /// Writes the workspace file `zcode.json` of the scratch tree with server `proj`.
    fn declare_in_workspace(s: &Stand, extra: Value) {
        fs::write(
            s.work.join("zcode.json"),
            json!({"mcp": {"servers": {"proj": s.server(extra)}}}).to_string(),
        )
        .unwrap();
    }

    /// Decision O2: a server declared in the workspace starts only after the user's word. The
    /// panel names the server, its file and its command line; "Do not start" starts nothing
    /// and is not asked again in this run; "Start once" starts it for this run (again after
    /// `/new`, asked again by a new screen); "Always start in this project" is stored, a
    /// second session object on the same database starts it without a question, a changed
    /// declaration asks again.
    #[test]
    fn a_workspace_server_asks_before_it_starts() {
        let s = stand("workspace");
        s.declare(json!({}));
        declare_in_workspace(&s, json!({}));
        let db = s.root.join("sessions.sqlite").display().to_string();
        let session_in = || {
            s.start(
                scratch_session(s.work.to_str().unwrap())
                    .with_store(ScreenStore::open(&db).unwrap()),
            )
        };
        let script = s.root.join("server.sh").display().to_string();
        let log = s.log.display().to_string();

        // The panel in place of the input box.
        let mut declined = session_in();
        let questions = declined.mcp_questions();
        assert_eq!(questions.len(), 1);
        let panel = polybius::chat_approval::mcp_question_panel(
            &questions[0],
            polybius::chat_approval::MCP_QUESTION_DEFAULT,
            panel_content_width(COLS, true),
        );
        let chat = Conversation::new(Some("m".to_string()), None);
        let screen = paint_screen(
            &chat,
            &Ui {
                panel: Some(panel),
                ..Ui::default()
            },
        );
        let top = find(&screen, "Start MCP server proj?");
        assert!(screen[top].contains('\u{256d}'), "{}", screen[top]);
        // The long paths wrap: the rows' texts are checked whole below.
        find(&screen, "Declared in ");
        find(&screen, "Command: sh");
        find(&screen, "A project file declares this server;");
        let once = find(&screen, "  Start once");
        assert!(screen[once + 1].contains("  Always start in this project"));
        assert!(screen[once + 2].contains("> Do not start"));
        assert!(screen[once + 3].contains("Up/Down choose, Enter confirms, Esc does not start it"));
        find(&screen, "MCP server proj waits for your answer");
        assert_eq!(
            questions[0].rows()[..2],
            [
                format!("Declared in {}", s.work.join("zcode.json").display()),
                format!("Command: sh {script} {log}"),
            ]
        );

        // "Do not start": nothing runs, the question is not asked again in this run.
        assert_eq!(
            answer(&declined, &[KeyCode::Esc]),
            "MCP server proj was not started."
        );
        assert!(declined.mcp_questions().is_empty());
        declined
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        assert_eq!(
            polybius::chat::mcp_command(&declined, "list"),
            "MCP servers:\n- proj: untrusted via stdio; 0 tools"
        );
        let mut chat = Conversation::new(Some("m".to_string()), None);
        assert!(session_command("/new", "", &mut chat, &mut declined, None));
        assert!(declined.mcp_questions().is_empty());
        assert!(s.groups().is_empty(), "no server process was started");
        declined.shut_down();

        // "Start once": started for this run, also after /new; a new screen asks again.
        let mut once = session_in();
        assert_eq!(
            answer(&once, &[KeyCode::Down, KeyCode::Enter]),
            "Starting MCP server proj."
        );
        once.mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        assert_eq!(s.groups().len(), 1);
        once.set_mode(CollaborationMode::Guarded);
        let driven = drive_in(
            &once,
            vec![
                tool_step("call_1", "mcp__proj__echo", &json!({"text": "proj"})),
                answer_step("Done."),
            ],
            Vec::new(),
        );
        assert_eq!(
            tool_result(&driven.fetch, 1)["content"],
            json!("echo: proj")
        );
        assert!(session_command("/new", "", &mut chat, &mut once, None));
        assert!(once.mcp_questions().is_empty());
        once.mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        assert_eq!(
            s.groups().len(),
            2,
            "started again after /new without a question"
        );
        let groups = s.groups();
        once.shut_down();
        assert_eq!(living(&groups), 0);
        let asks_again = session_in();
        assert_eq!(asks_again.mcp_questions().len(), 1);
        asks_again.shut_down();

        // "Always start in this project": stored; a restart starts it unasked.
        let always = session_in();
        assert_eq!(
            answer(&always, &[KeyCode::Up, KeyCode::Enter]),
            "Starting MCP server proj."
        );
        always
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        always.shut_down();
        let restarted = session_in();
        assert!(restarted.mcp_questions().is_empty());
        restarted
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        assert_eq!(
            polybius::chat::mcp_command(&restarted, "status"),
            "MCP servers:\n- proj: connected via stdio; 2 tools"
        );
        restarted.shut_down();
        assert_eq!(s.groups().len(), 4);

        // A changed declaration asks again.
        declare_in_workspace(&s, json!({"env": {"PROBE_FLAG": "1"}}));
        let changed = session_in();
        let questions = changed.mcp_questions();
        assert_eq!(questions.len(), 1);
        assert!(
            questions[0]
                .rows()
                .contains(&"Environment: PROBE_FLAG".to_string())
        );
        assert_eq!(s.groups().len(), 4, "nothing started before the answer");
        s.finish(&changed);
    }

    /// `/mcp` with the original's texts (lanes/t2/mcp_probe.ts M.*), the command in the list.
    #[test]
    fn the_mcp_command_answers_as_the_original() {
        use polybius::chat::mcp_command;
        let s = stand("command");
        let missing = s.root.join("no-such-program").display().to_string();
        s.declare(json!({"mine": s.server(json!({})), "gone": {"command": missing}}));
        declare_in_workspace(&s, json!({}));
        let session = s.session();
        session
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        let list = format!(
            "MCP servers:\n- gone: failed via stdio; 0 tools (ENOENT: no such file or directory, posix_spawn '{missing}')\n- mine: connected via stdio; 2 tools\n- proj: untrusted via stdio; 0 tools"
        );
        for args in ["", "list", "status", "LIST"] {
            assert_eq!(mcp_command(&session, args), list, "{args:?}");
        }
        assert_eq!(
            mcp_command(&session, "disconnect mine"),
            "MCP server mine: disconnected via stdio; 0 tools."
        );
        assert_eq!(
            mcp_command(&session, "connect mine"),
            "MCP server mine: connected via stdio; 2 tools."
        );
        assert_eq!(
            mcp_command(&session, "connect nope"),
            "Unable to connect MCP server nope: MCP server is not configured: nope"
        );
        assert_eq!(
            mcp_command(&session, "disconnect nope"),
            "MCP server is not connected: nope"
        );
        let usage = "Usage: /mcp [list|status|connect <server>|disconnect <server>]";
        assert_eq!(mcp_command(&session, "bogus"), usage);
        assert_eq!(mcp_command(&session, "connect"), usage);
        // `connect` of a waiting workspace server starts it once (the user named it).
        assert_eq!(
            mcp_command(&session, "connect proj"),
            "MCP server proj: connected via stdio; 2 tools."
        );
        assert!(session.mcp_questions().is_empty());
        assert_eq!(
            mcp_command(&scratch_session(s.work.to_str().unwrap()), "list"),
            "MCP is not available in this client."
        );
        let listed = polybius::chat_view::COMMANDS
            .iter()
            .find(|(name, _)| *name == "/mcp")
            .expect("/mcp in the command list");
        let summary = polybius::chat_mcp::MCP_HELP_LINE
            .split_once("  ")
            .unwrap()
            .1;
        assert!(listed.1.starts_with(summary), "{}", listed.1);
        s.finish(&session);
    }

    /// The processes whose command line runs this test's stand-in script (the process table's
    /// `/proc/<pid>/cmdline`), zombies included: the proof that none is left, also when none
    /// was ever started.
    fn running(s: &Stand) -> usize {
        let script = s.root.join("server.sh").display().to_string();
        fs::read_dir("/proc")
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.bytes().all(|b| b.is_ascii_digit()))
            })
            .filter_map(|entry| fs::read(entry.path().join("cmdline")).ok())
            .filter(|cmdline| {
                cmdline
                    .split(|byte| *byte == 0)
                    .any(|arg| arg == script.as_bytes())
            })
            .count()
    }

    /// A session on database `db` started as the screen starts one: the start mode of `args`
    /// (`apply_start_mode` after `parse_args`), the servers (`App::new`), then the first tick's
    /// `start_unasked_mcp`. Returns the session and the notices that tick adds.
    fn screen_start(s: &Stand, db: &str, args: &[&str]) -> (ChatSession, Vec<String>) {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        let options = polybius::chat::parse_args(&args, |_| None).unwrap();
        let session =
            scratch_session(s.work.to_str().unwrap()).with_store(ScreenStore::open(db).unwrap());
        polybius::chat::apply_start_mode(&session, &options);
        let session = s.start(session);
        let notices = session.start_unasked_mcp();
        (session, notices)
    }

    /// The notice of a server started without the question.
    fn unasked(s: &Stand, label: &str) -> String {
        format!(
            "MCP server proj started from {} ({label}: not asked)",
            s.work.join("zcode.json").display()
        )
    }

    /// BRIEF-16 (the user's decision: yolo mode asks nothing). Build mode asks; `--yolo`,
    /// `--mode guarded`, `--mode yolo` and a project whose stored mode is yolo start the
    /// workspace server without the panel as "start once" with a notice row naming the server
    /// and its file; the server's tools run; nothing is stored (a second session object in
    /// build mode asks again, the store trusts nothing).
    #[test]
    fn yolo_at_start_starts_a_workspace_server_without_the_question() {
        let s = stand("yolo-start");
        s.declare(json!({}));
        declare_in_workspace(&s, json!({}));
        let db = s.root.join("sessions.sqlite").display().to_string();
        let work = s.work.display().to_string();

        // Build mode: the question waits, nothing runs.
        let (build_mode, notices) = screen_start(&s, &db, &[]);
        assert_eq!(build_mode.tui_mode(), CollaborationMode::Build);
        assert!(notices.is_empty());
        assert_eq!(build_mode.mcp_questions().len(), 1);
        build_mode
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        assert!(s.groups().is_empty(), "build mode started nothing");
        build_mode.shut_down();

        // `--yolo`: started unasked, the notice painted, no panel.
        let (yolo, notices) = screen_start(&s, &db, &["--yolo"]);
        assert!(yolo.yolo_on());
        assert_eq!(notices, [unasked(&s, "yolo")]);
        assert!(yolo.mcp_questions().is_empty());
        let mut chat = Conversation::new(Some("m".to_string()), None);
        for text in &notices {
            chat.notice(text.clone(), false);
        }
        let panel = yolo.mcp_questions().first().map(|question| {
            polybius::chat_approval::mcp_question_panel(
                question,
                polybius::chat_approval::MCP_QUESTION_DEFAULT,
                panel_content_width(COLS, true),
            )
        });
        assert!(panel.is_none(), "no question panel");
        let screen = paint_screen(
            &chat,
            &Ui {
                panel,
                ..Ui::default()
            },
        );
        // The long scratch path wraps: the notice's rows are read as one text.
        let top = find(&screen, "MCP server proj started from ");
        let painted = screen[top..top + 4]
            .iter()
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(painted.contains("(yolo: not asked)"), "{painted}");
        assert!(
            screen
                .iter()
                .all(|line| !line.contains("Start MCP server proj?"))
        );
        assert!(matches!(
            chat.items.last(),
            Some(Item::Notice { error: false, .. })
        ));
        let driven = drive_in(
            &yolo,
            vec![
                tool_step("call_1", "mcp__proj__echo", &json!({"text": "unasked"})),
                answer_step("Done."),
            ],
            Vec::new(),
        );
        assert_eq!(driven.end, TurnEnd::Complete);
        assert_eq!(
            tool_result(&driven.fetch, 1)["content"],
            json!("echo: unasked")
        );
        assert_eq!(s.groups().len(), 1);
        yolo.shut_down();

        // Nothing is stored: the store trusts nothing, a second session object in build mode
        // asks again.
        assert!(
            ScreenStore::open(&db)
                .unwrap()
                .trusted_workspace_servers(&work)
                .is_empty()
        );
        let (second, notices) = screen_start(&s, &db, &[]);
        assert!(notices.is_empty());
        assert_eq!(second.mcp_questions().len(), 1);
        second.shut_down();
        assert_eq!(s.groups().len(), 1, "the second session started nothing");

        // `--mode guarded` and `--mode yolo` count the same.
        for (args, label) in [("guarded", "yolo"), ("yolo", "Unrestricted")] {
            let (started, notices) = screen_start(&s, &db, &["--mode", args]);
            assert_eq!(notices, [unasked(&s, label)], "--mode {args}");
            started
                .mcp
                .as_ref()
                .unwrap()
                .wait_ready(&CancelToken::new())
                .unwrap();
            started.shut_down();
        }
        assert_eq!(s.groups().len(), 3);

        // A project whose stored mode is the original's yolo counts the same.
        let chooser =
            scratch_session(s.work.to_str().unwrap()).with_store(ScreenStore::open(&db).unwrap());
        polybius::chat::mode_command(&chooser, "yolo");
        let (stored, notices) = screen_start(&s, &db, &[]);
        assert_eq!(stored.tui_mode(), CollaborationMode::Yolo);
        assert_eq!(notices, [unasked(&s, "Unrestricted")]);
        stored
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        assert_eq!(s.groups().len(), 4);
        s.finish(&stored);
        assert_eq!(running(&s), 0, "no stand-in left in the process table");
    }

    /// BRIEF-16: the mode keys pass the open question; Shift+Tab into build leaves it open, F5
    /// (yolo) answers it as "start once"; switching back to build keeps the server running, a
    /// `/new` starts it again unasked (it was answered in this run), a changed declaration
    /// asks again in build mode and Shift+Tab into yolo answers that one.
    #[test]
    fn switching_to_yolo_while_the_question_waits_starts_the_server() {
        use polybius::chat::mode_key;
        let s = stand("yolo-switch");
        s.declare(json!({}));
        declare_in_workspace(&s, json!({}));
        let session = scratch_session(s.work.to_str().unwrap());
        session.set_mode(CollaborationMode::Plan);
        let mut session = s.start(session);
        assert_eq!(session.mcp_questions().len(), 1);
        assert!(session.start_unasked_mcp().is_empty(), "plan mode asks");

        // Shift+Tab: plan -> build, the question stays.
        assert_eq!(
            mode_key(&session, &key(KeyCode::BackTab)).as_deref(),
            Some("Mode switched to Build.")
        );
        assert!(session.start_unasked_mcp().is_empty(), "build mode asks");
        assert_eq!(session.mcp_questions().len(), 1);
        assert_eq!(mode_key(&session, &key(KeyCode::Down)), None);

        // F5 while the question waits: answered, started.
        let status = mode_key(&session, &key(KeyCode::F(5))).unwrap();
        assert!(status.starts_with("yolo ON:"), "{status}");
        assert_eq!(session.start_unasked_mcp(), [unasked(&s, "yolo")]);
        assert!(session.mcp_questions().is_empty());
        assert!(session.start_unasked_mcp().is_empty(), "answered once");
        session
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        let first = s.groups();
        assert_eq!(first.len(), 1);

        // Back to build: the server keeps running.
        assert_eq!(
            mode_key(&session, &key(KeyCode::F(5))).as_deref(),
            Some("yolo off: back to Build.")
        );
        assert!(session.start_unasked_mcp().is_empty());
        assert_eq!(
            polybius::chat::mcp_command(&session, "list"),
            "MCP servers:\n- proj: connected via stdio; 2 tools"
        );
        assert!(living(&first) >= 1);
        // The control of `running`: it sees a stand-in that runs (its line-reading subshells
        // carry the same command line, hence at least one).
        assert!(
            running(&s) >= 1,
            "the process table shows the running stand-in"
        );

        // `/new` in build: answered in this run, so started again without a question.
        let mut chat = Conversation::new(Some("m".to_string()), None);
        assert!(session_command("/new", "", &mut chat, &mut session, None));
        assert!(session.mcp_questions().is_empty());
        session
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        assert_eq!(s.groups().len(), 2);

        // A declaration not seen in this run asks again in build mode.
        declare_in_workspace(&s, json!({"env": {"PROBE_FLAG": "1"}}));
        assert!(session_command("/new", "", &mut chat, &mut session, None));
        assert_eq!(session.mcp_questions().len(), 1);
        assert!(session.start_unasked_mcp().is_empty());
        assert_eq!(s.groups().len(), 2, "nothing started before the answer");

        // Shift+Tab: build -> yolo (guarded) answers it.
        assert_eq!(
            mode_key(&session, &key(KeyCode::BackTab)).as_deref(),
            Some("Mode switched to yolo.")
        );
        assert_eq!(session.start_unasked_mcp(), [unasked(&s, "yolo")]);
        session
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        assert_eq!(s.groups().len(), 3);
        s.finish(&session);
        assert_eq!(running(&s), 0, "no stand-in left in the process table");
    }

    /// BRIEF-16: a server refused in build mode stays refused in yolo and in Unrestricted, also
    /// after `/new`; no process ever runs the stand-in.
    #[test]
    fn a_server_refused_in_build_mode_stays_refused_in_yolo() {
        let s = stand("yolo-refused");
        s.declare(json!({}));
        declare_in_workspace(&s, json!({}));
        let mut session = s.session();
        assert_eq!(
            answer(&session, &[KeyCode::Esc]),
            "MCP server proj was not started."
        );
        let status = polybius::chat::mode_key(&session, &key(KeyCode::F(5))).unwrap();
        assert!(status.starts_with("yolo ON:"), "{status}");
        assert!(session.start_unasked_mcp().is_empty());
        let mut chat = Conversation::new(Some("m".to_string()), None);
        assert!(session_command("/new", "", &mut chat, &mut session, None));
        assert!(session.mcp_questions().is_empty());
        assert!(session.start_unasked_mcp().is_empty());
        polybius::chat::mode_command(&session, "yolo");
        assert_eq!(session.tui_mode(), CollaborationMode::Yolo);
        assert!(session.start_unasked_mcp().is_empty());
        session
            .mcp
            .as_ref()
            .unwrap()
            .wait_ready(&CancelToken::new())
            .unwrap();
        assert_eq!(
            polybius::chat::mcp_command(&session, "list"),
            "MCP servers:\n- proj: untrusted via stdio; 0 tools"
        );
        session.shut_down();
        assert!(s.groups().is_empty(), "no server process was started");
        assert_eq!(running(&s), 0, "no stand-in in the process table");
        let _ = fs::remove_dir_all(&s.root);
    }
}
