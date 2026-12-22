//! `tools`: the chat screen's tools on real files, in a scratch directory under the build's own
//! temporary directory: the model-visible results of the Read tool as the ported handler
//! produces them (numbered lines, ranges, the unchanged stub, empty files, errors).

use std::fs;
use std::path::PathBuf;

use polybius::chat_session::ChatSession;
use polybius::chat_tools::ChatTools;
use serde_json::{Value, json};
use zc_core::tool::types::ExecutableToolCall;
use zc_rt::CancelToken;
use zc_tui::app_model::ToolPartStatus;

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("tools-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// (lane t18 run 10) A session as `ChatSession::new` builds it, with its command output,
/// temporary files and subagent output under this test binary's scratch directory instead of
/// directories derived from HOME (`ChatSession::new_with_exec_options`).
fn scratch_session(working_directory: &str) -> ChatSession {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("session-roots-tools-{}", std::process::id()));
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

fn read(tools: &ChatTools, input: Value) -> (String, bool, Option<ToolPartStatus>) {
    let outcome = tools.execute(
        &ExecutableToolCall {
            model_call_wrapper: None,
            id: "c".to_string(),
            name: "Read".to_string(),
            input,
        },
        &CancelToken::new(),
        None,
    );
    (
        outcome.result.content,
        outcome.result.is_error,
        outcome.patch.status,
    )
}

#[test]
fn read_numbers_lines_reads_ranges_and_reports_an_unchanged_file() {
    let dir = scratch("read");
    let tools = ChatTools::new(scratch_session(dir.to_str().unwrap()));
    fs::write(dir.join("a.txt"), "one\r\ntwo\nthree").unwrap();
    let (text, error, status) = read(&tools, json!({"file_path": "a.txt"}));
    assert_eq!(text, "1\tone\n2\ttwo\n3\tthree");
    assert!(!error);
    assert_eq!(status, Some(ToolPartStatus::Completed));
    // The same whole read again: the file did not change.
    let (again, _, _) = read(&tools, json!({"file_path": dir.join("a.txt")}));
    assert_eq!(
        again,
        "Wasted call \u{2014} file unchanged since your last Read. Refer to that earlier tool_result instead."
    );
    let (range, _, _) = read(
        &tools,
        json!({"file_path": "a.txt", "offset": 2, "limit": 1}),
    );
    assert_eq!(range, "2\ttwo");
    let (past, _, _) = read(&tools, json!({"file_path": "a.txt", "offset": 9}));
    assert_eq!(
        past,
        "<system-reminder>Warning: the file exists but is shorter than the provided offset (9). The file has 3 lines.</system-reminder>"
    );
    // An empty file read whole: `normalizeReadTextOutput` turns its 0 lines into 1, so the
    // reference's formatter takes the "shorter than the offset" branch, as here.
    fs::write(dir.join("empty.txt"), "").unwrap();
    let (empty, _, _) = read(&tools, json!({"file_path": "empty.txt"}));
    assert_eq!(
        empty,
        "<system-reminder>Warning: the file exists but is shorter than the provided offset (1). The file has 1 lines.</system-reminder>"
    );
    // Read with offset 0 keeps the 0 lines and gets the empty-file reminder.
    let (zero, _, _) = read(&tools, json!({"file_path": "empty.txt", "offset": 0}));
    assert_eq!(
        zero,
        "<system-reminder>Warning: the file exists but the contents are empty.</system-reminder>"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// What the original Read answers for a directory, by the executor's model text
/// (lanes/t3/read_directory_probe.ts): the adapter's `is_directory` error message, with the path
/// as resolved (a trailing slash stays), whatever the range.
#[test]
fn a_directory_gets_the_original_answer() {
    let dir = scratch("directory");
    let d = dir.display().to_string();
    let tools = ChatTools::new(scratch_session(&d));
    fs::create_dir_all(dir.join("sub/inner")).unwrap();
    fs::write(dir.join("sub/a.txt"), "a\n").unwrap();
    let cases = [
        (json!({"file_path": format!("{d}/sub")}), format!("{d}/sub")),
        (json!({"file_path": "sub"}), format!("{d}/sub")),
        (
            json!({"file_path": format!("{d}/sub/")}),
            format!("{d}/sub/"),
        ),
        (json!({"file_path": d}), d.clone()),
        (
            json!({"file_path": format!("{d}/sub"), "offset": 2, "limit": 3}),
            format!("{d}/sub"),
        ),
    ];
    for (input, path) in cases {
        let (text, error, status) = read(&tools, input.clone());
        assert_eq!(
            text,
            format!("Cannot read directory as text file: {path}"),
            "{input}"
        );
        assert!(error);
        assert_eq!(status, Some(ToolPartStatus::Failed));
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_errors_reach_the_model_as_error_results() {
    let dir = scratch("errors");
    let tools = ChatTools::new(scratch_session(dir.to_str().unwrap()));
    fs::create_dir(dir.join("sub")).unwrap();
    let (directory, error, status) = read(&tools, json!({"file_path": "sub"}));
    assert!(error);
    assert_eq!(status, Some(ToolPartStatus::Failed));
    assert_eq!(
        directory,
        format!(
            "Cannot read directory as text file: {}",
            dir.join("sub").display()
        )
    );
    fs::write(dir.join("blob.dat"), [0u8, 1, 2, 3]).unwrap();
    let (binary, _, _) = read(&tools, json!({"file_path": "blob.dat"}));
    assert_eq!(
        binary,
        format!(
            "Unsupported or binary text encoding: {}",
            dir.join("blob.dat").display()
        )
    );
    let (zip, _, _) = read(&tools, json!({"file_path": "x.zip"}));
    assert_eq!(
        zip,
        "<tool_use_error>This tool cannot read binary files. The file appears to be a binary .zip file. Please use appropriate tools for binary file analysis.</tool_use_error>"
    );
    let _ = fs::remove_dir_all(&dir);
}
