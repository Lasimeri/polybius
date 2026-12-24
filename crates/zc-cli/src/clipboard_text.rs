//! Port of `apps/zcode-cli/packages/cli/src/clipboard-text.ts` (148 lines): puts a text on the
//! clipboard, through the terminal (OSC 52) and through a clipboard program of the system.
//!
//! What it runs and writes is given in [`NodeClipboardTextWriterOptions`]; the tests replace both
//! and never touch a clipboard. The rows are in lanes/t23/clipboard_text_probe.out.
//!
//! Differences from the TypeScript:
//! - `stdout.write` answers whether the text went out; its `false` for a full buffer, which the
//!   original ignores, has no counterpart.
//! - The writer blocks until the clipboard program has ended.
//!
//! Read, not probed: [`run_command_text`] (the original does not export its runner).

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;

use zc_adapters::auth::credential_cipher::node_platform;
use zc_libs::codec::base64_encode;
use zc_tui::types::TuiWriteClipboardText;

const DEFAULT_MAX_CLIPBOARD_TEXT_BYTES: usize = 1024 * 1024;
const OSC_52_CLIPBOARD_TARGET: &str = "c";
const OSC_52_PREFIX: &str = "\x1b]52;";
const OSC_52_SUFFIX: &str = "\x07";
const POWERSHELL_SET_CLIPBOARD: &str = "Set-Clipboard -Value ([Console]::In.ReadToEnd())";

/// `TextCommandRunner`: runs a program with its arguments and the text on its standard input. The
/// answer is the exit code: `None` after a signal, -1 when the program did not start.
pub type TextCommandRunner =
    Arc<dyn Fn(&str, &[&str], &str) -> Result<Option<i32>, String> + Send + Sync>;

/// `ClipboardTextOutput`: writes to the terminal.
pub type ClipboardTextOutput = Arc<dyn Fn(&str) -> std::io::Result<()> + Send + Sync>;

/// `NodeClipboardTextWriterOptions`.
#[derive(Clone, Default)]
pub struct NodeClipboardTextWriterOptions {
    /// `maxBytes` (default: 1 MiB).
    pub max_bytes: Option<usize>,
    /// `platform`, by Node's name (default: this system's).
    pub platform: Option<String>,
    /// `runCommand` (default: starts the program).
    pub run_command: Option<TextCommandRunner>,
    /// `stdout`: without it the terminal gets nothing.
    pub stdout: Option<ClipboardTextOutput>,
}

/// `createNodeClipboardTextWriter(options)`.
pub fn create_node_clipboard_text_writer(
    options: NodeClipboardTextWriterOptions,
) -> TuiWriteClipboardText {
    let max_bytes = options
        .max_bytes
        .unwrap_or(DEFAULT_MAX_CLIPBOARD_TEXT_BYTES);
    let platform = options
        .platform
        .unwrap_or_else(|| node_platform().to_string());
    let run_command = options
        .run_command
        .unwrap_or_else(|| Arc::new(|file, args, input| Ok(run_command_text(file, args, input))));
    let stdout = options.stdout;

    Arc::new(move |text| {
        if text.len() > max_bytes {
            return Err(format!("Clipboard text exceeds {max_bytes} bytes."));
        }
        if text.is_empty() {
            return Ok(());
        }
        let wrote_osc52 = write_osc52(stdout.as_ref(), text);
        let copied_native = write_native_clipboard_text(text, &platform, &run_command)?;
        if !wrote_osc52 && !copied_native {
            return Err("No text clipboard target accepted the selected text.".to_string());
        }
        Ok(())
    })
}

fn write_osc52(stdout: Option<&ClipboardTextOutput>, text: &str) -> bool {
    let Some(write) = stdout else {
        return false;
    };
    let encoded = base64_encode(text.as_bytes());
    write(&format!(
        "{OSC_52_PREFIX}{OSC_52_CLIPBOARD_TARGET};{encoded}{OSC_52_SUFFIX}"
    ))
    .is_ok()
}

/// The first program that ends with 0 has taken the text.
fn write_native_clipboard_text(
    input: &str,
    platform: &str,
    run_command: &TextCommandRunner,
) -> Result<bool, String> {
    for (file, args) in native_clipboard_commands(platform) {
        if run_command(file, args, input)? == Some(0) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The clipboard programs of a platform with their arguments, in the order they are tried.
fn native_clipboard_commands(platform: &str) -> &'static [(&'static str, &'static [&'static str])] {
    match platform {
        "darwin" => &[("pbcopy", &[])],
        "linux" => &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ],
        "win32" => &[(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                POWERSHELL_SET_CLIPBOARD,
            ],
        )],
        _ => &[],
    }
}

/// `runCommandText(file, args, { input })`. A program that ends without reading its input is no
/// error, and its end is not held up by input nobody reads.
fn run_command_text(file: &str, args: &[&str], input: &str) -> Option<i32> {
    let started = Command::new(file)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = started else {
        return Some(-1);
    };
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    child.wait().map_or(Some(-1), |status| status.code())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t23/clipboard_text_probe.out");

    /// Calls the writer as the probe did: the answer, what was written, what was run.
    fn call(row: &Value, text: &str) -> (Value, Vec<String>, Vec<Value>) {
        let written = Arc::new(Mutex::new(Vec::new()));
        let ran = Arc::new(Mutex::new(Vec::new()));
        let mode = row["stdout"].as_str().unwrap_or("ok").to_string();
        let sink = written.clone();
        let stdout: ClipboardTextOutput = {
            let throws = mode == "throws";
            Arc::new(move |chunk| {
                if throws {
                    return Err(std::io::Error::other("the output is closed"));
                }
                sink.lock().unwrap().push(chunk.to_string());
                Ok(())
            })
        };
        let exits = row["exits"].as_array().cloned().unwrap_or(vec![json!(0)]);
        let runs = ran.clone();
        let run_command: TextCommandRunner = Arc::new(move |file, args, input| {
            let mut runs = runs.lock().unwrap();
            let exit = exits.get(runs.len()).cloned().unwrap_or(json!(-1));
            runs.push(json!([file, args, input]));
            if exit == "throws" {
                return Err("the runner failed".to_string());
            }
            Ok(exit.as_i64().map(|code| code as i32))
        });
        let write = create_node_clipboard_text_writer(NodeClipboardTextWriterOptions {
            max_bytes: row["maxBytes"].as_u64().map(|bytes| bytes as usize),
            platform: Some(row["platform"].as_str().unwrap_or("linux").to_string()),
            run_command: Some(run_command),
            stdout: (mode != "none").then_some(stdout),
        });
        let answer = match write(text) {
            Ok(()) => json!("ok"),
            Err(message) => json!({ "error": message }),
        };
        let (written, ran) = (written.lock().unwrap(), ran.lock().unwrap());
        (answer, written.clone(), ran.clone())
    }

    #[test]
    fn every_recorded_case_is_equal() {
        let mut cases = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row of the record");
            if let Some(repeat) = row["repeat"].as_u64() {
                let (answer, written, ran) = call(&row, &"a".repeat(repeat as usize));
                assert_eq!(answer, row["answer"], "{repeat}");
                assert_eq!(json!(written.concat().len()), row["writtenLength"]);
                assert_eq!(json!(ran.len()), row["runs"], "{repeat}");
            } else {
                let (answer, written, ran) = call(&row, row["text"].as_str().expect("a text"));
                assert_eq!(answer, row["answer"], "{}", row["name"]);
                assert_eq!(json!(written), row["written"], "{}", row["name"]);
                assert_eq!(json!(ran), row["ran"], "{}", row["name"]);
            }
            cases += 1;
        }
        assert_eq!(cases, 25);
    }

    /// With programs that know no clipboard: the text arrives whole, the exit code comes back, a
    /// program that reads nothing does not hang, one that is not there answers -1.
    #[cfg(unix)]
    #[test]
    fn a_program_gets_the_text_and_answers_its_exit_code() {
        let text = "x".repeat(300_000);
        let counts = "test \"$(wc -c)\" -eq 300000";
        assert_eq!(run_command_text("sh", &["-c", counts], &text), Some(0));
        assert_eq!(run_command_text("sh", &["-c", "exit 3"], &text), Some(3));
        assert_eq!(run_command_text("sh", &["-c", "kill -9 $$"], &text), None);
        let missing = "/nonexistent/no-such-program";
        assert_eq!(run_command_text(missing, &[], &text), Some(-1));
    }
}
