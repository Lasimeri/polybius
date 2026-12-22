//! `bash_tool`: the Bash tool of the chat screen end to end. Whole turns of the agent loop run
//! against a scripted provider (the canned fetch of zc-aisdk) whose model calls Bash; a prompter
//! allows every call; the commands run in real shells through the ported execution adapter in a
//! scratch directory under the build's own temporary directory (the adapter's output root,
//! capture directory and `HOME` are there too, so the user's shell setup plays no part).
//!
//! The texts the model reads are the ones the original produces for the same results
//! (lanes/coord/bash_core_probe.ts and the adapter code paths ported in zc-adapters/src/exec).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use polybius::chat_agent::{TurnSpec, run_turn};
use polybius::chat_client::{Endpoint, NetEvent, Sampling, TurnEnd};
use polybius::chat_parts::PartChange;
use polybius::chat_session::{ChatSession, user_message};
use polybius::chat_tools::{
    ApprovalPrompter, ChatTools, PermissionAsk, ToolPermissionAnswer, ToolPermissionRequest,
};
use polybius::chat_tools_exec::{
    ExecPorts, NoticeSealReason, SubagentTaskStop, background_agent_stopped_reason, ports_with,
    take_handler_telemetry, tool_performance,
};
use serde_json::{Value, json};
use zc_adapters::exec::NodeExecutionAdapterOptions;
use zc_aisdk::fetch::{Canned, CannedFetch, SharedFetch};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::model::index::ModelUsage;
use zc_contracts::tools::agent::{AgentOutput, AgentTextContentBlock};
use zc_core::runtime_task::registry::{RuntimeTaskSnapshot, RuntimeTaskType};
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

/// (lane t18 run 10) A session as `ChatSession::new` builds it, with its command output,
/// temporary files and subagent output under this test binary's scratch directory instead of
/// directories derived from HOME (`ChatSession::new_with_exec_options`).
fn scratch_session(working_directory: &str) -> ChatSession {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("session-roots-bash-tool-{}", std::process::id()));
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
    tools_and_ports(dir, shell).0
}

/// The screen's tools on the screen's ports (the shared adapter, with the background lifecycle).
fn tools_and_ports(dir: &Path, shell: &str) -> (ChatTools, ExecPorts) {
    let mut session = scratch_session(dir.join("ws").to_str().unwrap());
    let options = NodeExecutionAdapterOptions {
        output_root_dir: Some(dir.join("out").display().to_string()),
        cwd_capture_dir: Some(dir.join("cwd").display().to_string()),
        process_env: Some(child_env(dir, shell)),
        progress_threshold_ms: Some(100),
        progress_interval_ms: Some(100),
        ..NodeExecutionAdapterOptions::default()
    };
    let ports = ports_with(move || options.clone());
    session.exec = ports.clone();
    let mut tools = ChatTools::new(session);
    tools.set_prompter(Arc::new(AllowAll));
    (tools, ports)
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
    // The golden request ran with the embedded-search branch on; the screen's search switch
    // (`EMBEDDED_SEARCH_BRANCH_ENABLED`) is off, so the golden text is checked on the entry of
    // the other configuration, and the parameters on the screen's entry (they do not depend on
    // the switch).
    let embedded = polybius::chat_tools_exec::entries_for(true);
    let definition_description = embedded[0].metadata.description.clone();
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
        definition_description.as_deref(),
        bash["function"]["description"].as_str()
    );
    assert_eq!(
        zc_json::stringify::to_string(&definition.input_schema),
        zc_json::stringify::to_string(&bash["function"]["parameters"])
    );
}

// ---- search tools (Glob, Grep), the original's configuration with embedded search off ----

/// The Bash description of the screen, printed by the original for
/// `createBashToolEntry({ embeddedSearchEnabled: false })` (lanes/t2/search_probe.ts).
const BASH_EMBEDDED_SEARCH_OFF: &str = "Executes a bash command and returns its output.\n\n- Working directory persists between calls, but prefer absolute paths \u{2014} `cd` in a compound command can trigger a permission prompt. Shell state (env vars, functions) does not persist; the shell is initialized from the user's profile.\n- IMPORTANT: Avoid using this tool to run `find`, `grep`, `cat`, `head`, `tail`, `sed`, `awk`, or `echo` commands, unless explicitly instructed or after you have verified that a dedicated tool cannot accomplish your task. Instead, use the appropriate dedicated tool as this will provide a much better experience for the user.\n- `timeout` is in milliseconds: default 120000, max 600000.\n- `run_in_background` runs the command detached: it keeps running across turns and re-invokes you when it exits. No `&` needed.\n\n# Git\n- Interactive flags (`-i`, e.g. `git rebase -i`, `git add -i`) are not supported in this environment.\n- Use the `gh` CLI for GitHub operations (PRs, issues, API).\n- Commit or push only when the user asks. If on the default branch, branch first.";

const GLOB_DESCRIPTION: &str = "Fast file pattern matching. Supports glob patterns like \"**/*.js\" or \"src/**/*.ts\". Returns matching file paths sorted by modification time.";
const GLOB_SCHEMA: &str = r#"{"type":"object","properties":{"pattern":{"type":"string","description":"The glob pattern to match files against"},"path":{"type":"string","description":"The directory to search in. If not specified, the current working directory will be used. IMPORTANT: Omit this field to use the default directory. DO NOT enter \"undefined\" or \"null\" - simply omit it for the default behavior. Must be a valid directory path if provided."}},"required":["pattern"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"#;

fn grep_description() -> String {
    "Content search built on ripgrep. Prefer this over `grep`/`rg` via Bash \u{2014} results integrate with the permission UI and file links.\n\n- Full regex syntax (e.g. \"log.*Error\", \"function\\s+\\w+\"). Ripgrep, not grep \u{2014} escape literal braces (`interface\\{\\}`).\n- Filter with `glob` (e.g. \"**/*.tsx\") or `type` (e.g. \"js\", \"py\", \"rust\").\n- `output_mode`: \"content\" (matching lines), \"files_with_matches\" (paths only, default), or \"count\".\n- `multiline: true` for patterns that span lines.".to_string()
}

fn grep_schema() -> String {
    concat!(
        r#"{"type":"object","properties":{"pattern":{"type":"string","description":"The regular expression pattern to search for in file contents"},"path":{"type":"string","description":"File or directory to search in (rg PATH). Defaults to current working directory."},"glob":{"type":"string","description":"Glob pattern to filter files (e.g. \"*.js\", \"*.{ts,tsx}\") - maps to rg --glob"},"output_mode":{"type":"string","enum":["content","files_with_matches","count"],"description":"Output mode: \"content\" shows matching lines (supports -A/-B/-C context, -n line numbers, head_limit), \"files_with_matches\" shows file paths (supports head_limit), \"count\" shows match counts (supports head_limit). Defaults to \"files_with_matches\"."},"-B":{"type":"number","description":"Number of lines to show before each match (rg -B). Requires output_mode: \"content\", ignored otherwise."},"-A":{"type":"number","description":"Number of lines to show after each match (rg -A). Requires output_mode: \"content\", ignored otherwise."},"-C":{"type":"number","description":"Alias for context."},"context":{"type":"number","description":"Number of lines to show before and after each match (rg -C). Requires output_mode: \"content\", ignored otherwise."},"-n":{"type":"boolean","description":"Show line numbers in output (rg -n). Requires output_mode: \"content\", ignored otherwise. Defaults to true."},"-i":{"type":"boolean","description":"Case insensitive search (rg -i)"},"-o":{"type":"boolean","description":"Print only the matched (non-empty) parts of each matching line, one match per output line (rg -o / --only-matching). Requires output_mode: \"content\", ignored otherwise. Defaults to false."},"type":{"type":"string","description":"File type to search (rg --type). Common types: js, py, rust, go, java, etc. More efficient than include for standard file types."},"head_limit":{"type":"number","description":"Limit output to first N lines/entries, equivalent to \"| head -N\". Works across all output modes: content (limits output lines), files_with_matches (limits file paths), count (limits count entries). Defaults to 250 when unspecified. Pass 0 for unlimited (use sparingly "#,
        "\u{2014}",
        r#" large result sets waste context)."},"offset":{"type":"number","description":"Skip first N lines/entries before applying head_limit, equivalent to \"| tail -n +N | head -N\". Works across all output modes. Defaults to 0."},"multiline":{"type":"boolean","description":"Enable multiline mode where . matches newlines and patterns can span lines (rg -U --multiline-dotall). Default: false."}},"required":["pattern"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"#
    )
    .to_string()
}

#[test]
fn the_screen_offers_bash_glob_and_grep_with_the_original_definitions() {
    let dir = scratch("search-definitions");
    let set = tools(&dir).tool_set();
    let names: Vec<&str> = set.iter().map(|(name, _)| name.as_str()).collect();
    let position = |name: &str| names.iter().position(|n| *n == name);
    let order: Vec<Option<usize>> = ["Bash", "Edit", "Glob", "Grep", "Read", "Write"]
        .iter()
        .map(|name| position(name))
        .collect();
    assert!(order.iter().all(Option::is_some), "{names:?}");
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{names:?}");
    let definition = |name: &str| {
        set.iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| {
                (
                    d.description.clone().unwrap_or_default(),
                    zc_json::stringify::to_string(&d.input_schema),
                )
            })
            .expect("offered")
    };
    assert_eq!(definition("Bash").0, BASH_EMBEDDED_SEARCH_OFF);
    assert_eq!(
        definition("Glob"),
        (GLOB_DESCRIPTION.to_string(), GLOB_SCHEMA.to_string())
    );
    assert_eq!(definition("Grep"), (grep_description(), grep_schema()));
}

/// The probe's fixture (lanes/t2/search_probe.ts), created in the same order with the same
/// modification times: the ripgrep engine reports files in directory order, which on this
/// file system (XFS) is creation order, as for the original's bundled engine.
fn search_fixture(name: &str) -> (PathBuf, PathBuf) {
    let base = scratch(name);
    let root = base.join("fixture");
    let outside = base.join("search-outside");
    let set_mtime = |path: &Path, seconds: u64| {
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    };
    if !root.exists() {
        let files: [(&str, &str, u64); 9] = [
            (
                "a.ts",
                "const x = 1;\nfunction foo() {\n  return x;\n}\n",
                1_700_000_005,
            ),
            ("b.js", "foo bar\nFOO baz\nqux foo foo\n", 1_700_000_004),
            ("sub/c.ts", "let y = foo();\n", 1_700_000_003),
            ("sub/deep/d.md", "# Foo\nno match here\n", 1_700_000_002),
            (".git/hidden.ts", "foo\n", 1_700_000_009),
            (".hidden/e.ts", "foo hidden\n", 1_700_000_001),
            ("crlf.txt", "one\r\nfoo two\r\nthree\r\n", 1_700_000_000),
            (".ignore", "ignored.txt\n", 1_600_000_001),
            ("ignored.txt", "foo ignored\n", 1_600_000_001),
        ];
        for (file, content, mtime) in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            set_mtime(&path, mtime);
        }
        for index in 0..105 {
            let path = root.join("many").join(format!("f{index:03}.log"));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "x\n").unwrap();
            set_mtime(&path, 1_600_000_000);
        }
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("z.ts"), "foo outside\n").unwrap();
        set_mtime(&outside.join("z.ts"), 1_700_000_000);
    }
    (root, outside)
}

fn search_tools(
    root: &Path,
    engine: Option<zc_adapters::fs::index::TextSearchEngine>,
) -> ChatTools {
    let mut session = scratch_session(root.to_str().unwrap());
    if let Some(engine) = engine {
        session.file_system = Arc::new(zc_adapters::fs::index::NodeFileSystemAdapter::new(
            zc_adapters::fs::index::NodeFileSystemAdapterOptions {
                text_search_engine: Some(engine),
            },
        ));
    }
    // No prompter: Glob and Grep only read and must run without a question.
    ChatTools::new(session)
}

fn call(tools: &ChatTools, name: &str, input: Value) -> (String, bool) {
    let outcome = tools.execute(
        &zc_core::tool::types::ExecutableToolCall {
            model_call_wrapper: None,
            id: "call_search".to_string(),
            name: name.to_string(),
            input,
        },
        &CancelToken::new(),
        None,
    );
    (outcome.result.content, outcome.result.is_error)
}

#[test]
fn glob_finds_files_newest_first_as_the_original() {
    let (root, outside) = search_fixture("glob");
    let tools = search_tools(&root, None);
    let root_text = root.display().to_string();
    let cases = [
        (
            json!({"pattern": "**/*.ts"}),
            "a.ts\nsub/c.ts\n.hidden/e.ts".to_string(),
        ),
        (
            json!({"pattern": "*.ts"}),
            "a.ts\nsub/c.ts\n.hidden/e.ts".to_string(),
        ),
        (
            json!({"pattern": "*.{ts,js}"}),
            "a.ts\nb.js\nsub/c.ts\n.hidden/e.ts".to_string(),
        ),
        (json!({"pattern": "nomatch*"}), "No files found".to_string()),
        (
            json!({"pattern": "*.ts", "path": "sub"}),
            "sub/c.ts".to_string(),
        ),
        (
            json!({"pattern": "sub/**"}),
            "sub/c.ts\nsub/deep/d.md".to_string(),
        ),
        (json!({"pattern": "./a.ts"}), "a.ts".to_string()),
        (json!({"pattern": "**/d.md"}), "sub/deep/d.md".to_string()),
        (json!({"pattern": "[a-c].ts"}), "No files found".to_string()),
        (
            json!({"pattern": "*.ts", "path": "../search-outside"}),
            format!("{}/z.ts", outside.display()),
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(
            call(&tools, "Glob", input.clone()),
            (expected, false),
            "{input}"
        );
    }
    let mut many: Vec<String> = (0..100)
        .map(|index| format!("many/f{index:03}.log"))
        .collect();
    many.push(
        "(Results are truncated. Consider using a more specific path or pattern.)".to_string(),
    );
    assert_eq!(
        call(&tools, "Glob", json!({"pattern": "**/*.log"})),
        (many.join("\n"), false)
    );
    assert_eq!(
        call(&tools, "Glob", json!({"pattern": "  "})),
        ("Glob pattern must not be empty".to_string(), true)
    );
    assert_eq!(
        call(&tools, "Glob", json!({"pattern": "*", "path": "missing"})),
        (format!("File not found: {root_text}/missing"), true)
    );
}

fn ripgrep_on_path() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("rg").is_file()))
}

/// The rows both engines answer alike.
fn common_grep_rows(root: &Path, outside: &Path) -> Vec<(Value, String, bool)> {
    vec![
        (
            json!({"pattern": "foo", "glob": "*.ts"}),
            "Found 3 files\na.ts\nsub/c.ts\n.hidden/e.ts".to_string(),
            false,
        ),
        (
            json!({"pattern": "foo", "type": "js", "output_mode": "content"}),
            "b.js:1:foo bar\nb.js:3:qux foo foo".to_string(),
            false,
        ),
        (
            json!({"pattern": "return", "output_mode": "content", "-C": 1}),
            "a.ts:2:function foo() {\na.ts:3:  return x;\na.ts:4:}".to_string(),
            false,
        ),
        (
            json!({"pattern": "foo", "head_limit": 1}),
            "Found 1 file limit: 1\na.ts".to_string(),
            false,
        ),
        (
            json!({"pattern": "("}),
            "Invalid grep regular expression: (".to_string(),
            true,
        ),
        (
            json!({"pattern": "zzz"}),
            "No files found".to_string(),
            false,
        ),
        (
            json!({"pattern": "zzz", "output_mode": "content"}),
            "No matches found".to_string(),
            false,
        ),
        (
            json!({"pattern": "zzz", "output_mode": "count"}),
            "No matches found\n\nFound 0 total occurrences across 0 files.".to_string(),
            false,
        ),
        (
            json!({"pattern": "foo", "path": "sub"}),
            "Found 1 file\nsub/c.ts".to_string(),
            false,
        ),
        (
            json!({"pattern": "foo", "path": "b.js", "output_mode": "content"}),
            "b.js:1:foo bar\nb.js:3:qux foo foo".to_string(),
            false,
        ),
        (
            json!({"pattern": "foo", "path": "missing"}),
            format!("File not found: {}/missing", root.display()),
            true,
        ),
        (
            json!({"pattern": "two", "output_mode": "content"}),
            "crlf.txt:2:foo two".to_string(),
            false,
        ),
        (
            json!({"pattern": "foo", "path": "../search-outside", "output_mode": "content"}),
            format!("{}/z.ts:1:foo outside", outside.display()),
            false,
        ),
    ]
}

#[test]
fn grep_through_ripgrep_answers_as_the_originals_bundled_engine() {
    if !ripgrep_on_path() {
        eprintln!("skipped: no rg on PATH (the JavaScript engine test covers this host)");
        return;
    }
    let (root, outside) = search_fixture("grep-rg");
    let tools = search_tools(&root, None);
    let mut rows = common_grep_rows(&root, &outside);
    rows.extend([
        // ripgrep honours the `.ignore` file: ignored.txt is not found.
        (json!({"pattern": "foo"}), "Found 5 files\na.ts\nb.js\nsub/c.ts\n.hidden/e.ts\ncrlf.txt".to_string(), false),
        (json!({"pattern": "foo", "output_mode": "content"}), "a.ts:2:function foo() {\nb.js:1:foo bar\nb.js:3:qux foo foo\nsub/c.ts:1:let y = foo();\n.hidden/e.ts:1:foo hidden\ncrlf.txt:2:foo two".to_string(), false),
        (json!({"pattern": "foo", "output_mode": "content", "-n": false}), "a.ts:function foo() {\nb.js:foo bar\nb.js:qux foo foo\nsub/c.ts:let y = foo();\n.hidden/e.ts:foo hidden\ncrlf.txt:foo two".to_string(), false),
        (json!({"pattern": "foo", "-i": true, "output_mode": "count"}), "a.ts:1\nb.js:3\nsub/c.ts:1\nsub/deep/d.md:1\n.hidden/e.ts:1\ncrlf.txt:1\n\nFound 8 total occurrences across 6 files.".to_string(), false),
        (json!({"pattern": "foo", "output_mode": "content", "-B": 1}), "a.ts:1:const x = 1;\na.ts:2:function foo() {\nb.js:1:foo bar\nb.js:2:FOO baz\nb.js:3:qux foo foo\nsub/c.ts:1:let y = foo();\n.hidden/e.ts:1:foo hidden\ncrlf.txt:1:one\ncrlf.txt:2:foo two".to_string(), false),
        (json!({"pattern": "foo", "offset": 1}), "Found 4 files offset: 1\nb.js\nsub/c.ts\n.hidden/e.ts\ncrlf.txt".to_string(), false),
        (json!({"pattern": "foo", "output_mode": "content", "head_limit": 2, "offset": 1}), "b.js:1:foo bar\nb.js:3:qux foo foo\n\n[Showing results with pagination = limit: 2, offset: 1]".to_string(), false),
        (json!({"pattern": "foo\\(\\) \\{\\n  return", "multiline": true, "output_mode": "content"}), "a.ts:2:function foo() {\n  return x;".to_string(), false),
        (json!({"pattern": "fo+", "-o": true, "output_mode": "content"}), "a.ts:2:foo\nb.js:1:foo\nb.js:3:foo\nb.js:3:foo\nsub/c.ts:1:foo\n.hidden/e.ts:1:foo\ncrlf.txt:2:foo".to_string(), false),
    ]);
    for (input, expected, is_error) in rows {
        assert_eq!(
            call(&tools, "Grep", input.clone()),
            (expected, is_error),
            "{input}"
        );
    }
}

#[test]
fn grep_through_the_javascript_engine_answers_as_the_originals_fallback() {
    let (root, outside) = search_fixture("grep-js");
    let tools = search_tools(
        &root,
        Some(zc_adapters::fs::index::TextSearchEngine::Javascript),
    );
    let mut rows = common_grep_rows(&root, &outside);
    rows.extend([
        // The JavaScript engine reads no ignore files and lists content by path.
        (json!({"pattern": "foo"}), "Found 6 files\na.ts\nb.js\nsub/c.ts\n.hidden/e.ts\ncrlf.txt\nignored.txt".to_string(), false),
        (json!({"pattern": "foo", "output_mode": "content"}), ".hidden/e.ts:1:foo hidden\na.ts:2:function foo() {\nb.js:1:foo bar\nb.js:3:qux foo foo\ncrlf.txt:2:foo two\nignored.txt:1:foo ignored\nsub/c.ts:1:let y = foo();".to_string(), false),
        (json!({"pattern": "foo", "-i": true, "output_mode": "count"}), ".hidden/e.ts:1\na.ts:1\nb.js:3\ncrlf.txt:1\nignored.txt:1\nsub/c.ts:1\nsub/deep/d.md:1\n\nFound 9 total occurrences across 7 files.".to_string(), false),
        (json!({"pattern": "foo", "output_mode": "content", "head_limit": 2, "offset": 1}), "a.ts:2:function foo() {\nb.js:1:foo bar\n\n[Showing results with pagination = limit: 2, offset: 1]".to_string(), false),
        (json!({"pattern": "foo\\(\\) \\{\\n  return", "multiline": true, "output_mode": "content"}), "a.ts:2:foo() {".to_string(), false),
        (json!({"pattern": "fo+", "-o": true, "output_mode": "content"}), ".hidden/e.ts:1:foo\na.ts:2:foo\nb.js:1:foo\nb.js:3:foo\nb.js:3:foo\ncrlf.txt:2:foo\nignored.txt:1:foo\nsub/c.ts:1:foo".to_string(), false),
    ]);
    for (input, expected, is_error) in rows {
        assert_eq!(
            call(&tools, "Grep", input.clone()),
            (expected, is_error),
            "{input}"
        );
    }
}

/// The model text of a background task (lanes/t2/background_probe.ts, the original on its own
/// adapter): `Command running in background with ID: exec_<uuid>. Output is being written to:
/// <output root>/<session>/<tool call>-stdout.log. You will be notified when it completes. To
/// check interim output, use Read on that file path.` Returns the task id.
fn background_task_id(content: &str) -> String {
    let rest = content
        .strip_prefix("Command running in background with ID: exec_")
        .unwrap_or_else(|| panic!("a background answer: {content}"));
    assert!(
        content.ends_with(
            "-stdout.log. You will be notified when it completes. To check interim output, use Read on that file path."
        ),
        "{content}"
    );
    assert!(
        content.contains(". Output is being written to: "),
        "{content}"
    );
    format!("exec_{}", &rest[..36])
}

#[test]
fn echo_a_failure_and_a_command_moved_to_the_background_at_its_time_limit() {
    let dir = scratch("basic");
    let started = Instant::now();
    let (tools, ports) = tools_and_ports(&dir, "/bin/bash");
    let turn = run(
        tools,
        &[
            json!({"command": "echo hello", "description": "Say hello"}),
            json!({"command": "echo out; echo boom >&2; exit 2"}),
            json!({"command": "echo part; sleep 5", "timeout": 300}),
        ],
    );
    assert_eq!(turn.end, TurnEnd::Complete);
    let found = contents(&turn);
    assert_eq!(found[..2], ["hello", "Exit code 2\nout\nboom"]);
    // The original moves a command that overruns its time to the background instead of
    // stopping it (`auto_on_timeout`, lanes/t2/background_probe.ts row call_auto).
    let id = background_task_id(found[2]);
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "the time limit ended the foreground wait"
    );
    assert_eq!(ports.cancel_background_tasks(), [id]);
}

/// `value` as JSON with the three timing values of a command's telemetry printed as "T" (the
/// probe's mask).
fn masked_timing(value: &Value) -> String {
    let mut value = value.clone();
    if let Some(Value::Object(command)) = value.pointer_mut("/detail/command") {
        for key in ["runMs", "firstOutputMs", "noOutputMs"] {
            if let Some(field) = command.get_mut(key).filter(|field| field.is_number()) {
                *field = json!("T");
            }
        }
    }
    value.to_string()
}

#[test]
fn the_performance_field_of_a_bash_result_is_the_originals() {
    // lanes/t2/perf_probe.ts: the original's `mergeToolExecutionTelemetry(
    // readToolExecutionTelemetry(output), { permissionWaitMs, totalMs })` per command.
    const DETAIL: &str = r#""detail":{"kind":"command","command":"#;
    let cases = [
        (
            "echo",
            json!({"command": "echo hello"}),
            Some(7),
            r#"{"runMs":"T","noOutputMs":"T","exitCode":0,"timedOut":false,"outputBytes":6,"category":"other","count":1,"name":"echo","status":"completed","hash":"5924c5a73954bba4"}"#,
        ),
        (
            "fail",
            json!({"command": "echo out; echo boom >&2; exit 2"}),
            Some(7),
            r#"{"runMs":"T","noOutputMs":"T","exitCode":2,"timedOut":false,"outputBytes":9,"category":"other","count":3,"name":"compound","status":"failed","hash":"17aeff50ed83c527"}"#,
        ),
        (
            "blank",
            json!({"command": "   "}),
            Some(7),
            r#"{"category":"empty","count":0,"name":"empty","status":"completed","hash":"df3bef1c46e30321"}"#,
        ),
        (
            "printf",
            json!({"command": "printf abc"}),
            Some(7),
            r#"{"runMs":"T","noOutputMs":"T","exitCode":0,"timedOut":false,"outputBytes":3,"category":"other","count":1,"name":"other","status":"completed","hash":"4041500ddd0cd1ac"}"#,
        ),
        (
            "ls",
            json!({"command": "ls -a sub"}),
            Some(7),
            r#"{"runMs":"T","noOutputMs":"T","exitCode":0,"timedOut":false,"outputBytes":5,"category":"other","count":1,"name":"ls","status":"completed","hash":"823163a336404f19"}"#,
        ),
        (
            "compound",
            json!({"command": "cd sub && echo ok"}),
            Some(7),
            r#"{"runMs":"T","noOutputMs":"T","exitCode":0,"timedOut":false,"outputBytes":3,"category":"other","count":2,"name":"compound","status":"completed","hash":"d48d5f51bfdb6b87"}"#,
        ),
        (
            "dynamic",
            json!({"command": "echo $PROBE_UNSET_VARIABLE"}),
            Some(7),
            r#"{"runMs":"T","noOutputMs":"T","exitCode":0,"timedOut":false,"outputBytes":1,"category":"other","count":1,"name":"other","status":"completed","hash":"eeda0b1694970092"}"#,
        ),
        (
            "npmtest",
            json!({"command": "echo npm test"}),
            Some(7),
            r#"{"runMs":"T","noOutputMs":"T","exitCode":0,"timedOut":false,"outputBytes":9,"category":"test","count":1,"name":"echo","status":"completed","hash":"73e9ad5867bd7d48"}"#,
        ),
        (
            "timeout",
            json!({"command": "sleep 5", "timeout": 300}),
            Some(7),
            r#"{"runMs":"T","noOutputMs":"T","exitCode":143,"timedOut":true,"outputBytes":0,"category":"other","count":1,"name":"other","status":"timed_out","hash":"b98dd5a155ca6e1b"}"#,
        ),
        (
            "background",
            json!({"command": "sleep 1", "run_in_background": true}),
            None,
            r#"{"category":"other","count":1,"name":"other","status":"backgrounded","hash":"7f34efd54b5c9623"}"#,
        ),
    ];
    let dir = scratch("performance");
    let (tools, ports) = tools_and_ports(&dir, "/bin/bash");
    let mut found = Vec::new();
    for (label, input, permission_wait_ms, command) in &cases {
        let id = format!("call_{label}");
        let outcome = tools.execute(
            &zc_core::tool::types::ExecutableToolCall {
                model_call_wrapper: None,
                id: id.clone(),
                name: "Bash".to_string(),
                input: input.clone(),
            },
            &CancelToken::new(),
            None,
        );
        assert!(
            outcome.execution.output.get("perf").is_none(),
            "{label}: the output's JSON has no perf"
        );
        // R23: `execute` takes the handler's telemetry and puts the performance on the outcome;
        // its timings are real, so the detail is compared under this case's fixed fields.
        assert_eq!(
            take_handler_telemetry(&id),
            None,
            "{label}: taken by execute"
        );
        let detail = outcome
            .fields
            .perf
            .as_ref()
            .and_then(|perf| perf.get("detail"))
            .cloned()
            .unwrap_or(Value::Null);
        let mut performance = tool_performance(None, *permission_wait_ms, 42).unwrap();
        performance["detail"] = detail;
        let wait =
            permission_wait_ms.map_or(String::new(), |ms| format!(r#""permissionWaitMs":{ms},"#));
        found.push((
            *label,
            masked_timing(&performance),
            format!(r#"{{"totalMs":42,{wait}{DETAIL}{command}}}}}"#),
        ));
    }
    for (label, found, expected) in &found {
        assert_eq!(found, expected, "{label}");
    }
    // Another tool's call, a mismatched id and a call without a handler: the runner's fields.
    assert_eq!(take_handler_telemetry("call_echo"), None);
    assert_eq!(tool_performance(None, None, 5), Some(json!({"totalMs": 5})));
    ports.cancel_background_tasks();
}

/// The pids of the process group `pgid`, read from /proc (`stat` field 5).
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

#[test]
fn background_commands_run_on_and_the_stop_of_the_screen_kills_their_process_groups() {
    let dir = scratch("background");
    let (tools, ports) = tools_and_ports(&dir, "/bin/bash");
    let turn = run(
        tools,
        &[
            json!({"command": "sleep 30", "run_in_background": true}),
            json!({"command": "echo part; sleep 30", "timeout": 300}),
        ],
    );
    assert_eq!(turn.end, TurnEnd::Complete);
    let found = contents(&turn);
    let ids: Vec<String> = found
        .iter()
        .map(|content| background_task_id(content))
        .collect();
    let execution = ports.execution.clone().unwrap();
    let mut groups = Vec::new();
    for id in &ids {
        let snapshot = execution.get_background_task(id).unwrap().unwrap();
        assert_eq!(
            serde_json::to_value(snapshot.status).unwrap(),
            json!("running"),
            "{id}"
        );
        let pgid = snapshot.pid.expect("the root shell's pid");
        // The root shell leads its own process group (the sleep runs in it).
        assert!(!group_members(pgid).is_empty(), "group {pgid} of {id}");
        groups.push(pgid);
    }
    // Escape or the screen's exit: every background task stops.
    let mut stopped = ports.cancel_background_tasks();
    stopped.sort();
    let mut expected = ids.clone();
    expected.sort();
    assert_eq!(stopped, expected);
    let deadline = Instant::now() + Duration::from_secs(4);
    for pgid in groups {
        while !group_members(pgid).is_empty() {
            assert!(
                Instant::now() < deadline,
                "process group {pgid} survived the stop: {:?}",
                group_members(pgid)
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    for id in &ids {
        let snapshot = execution.get_background_task(id).unwrap().unwrap();
        assert_eq!(
            serde_json::to_value(snapshot.status).unwrap(),
            json!("cancelled"),
            "{id}"
        );
    }
    assert!(execution.close().is_ok());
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

/// Records every question (the command and the rule) and answers it with a denial, so that a
/// call that asks never runs.
#[derive(Default)]
struct RecordAsks(std::sync::Mutex<Vec<(String, String)>>);

impl ApprovalPrompter for RecordAsks {
    fn ask(
        &self,
        request: &ToolPermissionRequest<'_>,
        ask: &PermissionAsk,
        _cancel: &CancelToken,
    ) -> ToolPermissionAnswer {
        let command = request.call.input["command"]
            .as_str()
            .unwrap_or("")
            .to_string();
        self.0.lock().unwrap().push((command, ask.rule_id.clone()));
        ToolPermissionAnswer::Deny {
            message: "Denied in TUI".to_string(),
        }
    }
}

/// The screen's tools in `mode`, with `prompter` answering the questions.
fn tools_in_mode(
    dir: &Path,
    mode: zc_contracts::interfaces::session_port::CollaborationMode,
    prompter: Arc<RecordAsks>,
) -> ChatTools {
    let mut session = scratch_session(dir.join("ws").to_str().unwrap());
    session.set_mode(mode);
    let options = NodeExecutionAdapterOptions {
        output_root_dir: Some(dir.join("out").display().to_string()),
        cwd_capture_dir: Some(dir.join("cwd").display().to_string()),
        process_env: Some(child_env(dir, "/bin/bash")),
        ..NodeExecutionAdapterOptions::default()
    };
    session.exec = ports_with(move || options.clone());
    let mut tools = ChatTools::new(session);
    tools.set_prompter(prompter);
    tools
}

#[test]
fn read_only_commands_run_without_the_panel_and_the_rest_asks() {
    use zc_contracts::interfaces::session_port::CollaborationMode;
    let dir = scratch("read-only");
    fs::write(dir.join("ws").join("f"), "x1\ny2\nx3\n").unwrap();
    let rm = ["r", "m"].concat();

    // Build mode: read-only lines (lanes/t2/capability_probe.ts: readOnly) run at once.
    let asks = Arc::new(RecordAsks::default());
    let build = tools_in_mode(&dir, CollaborationMode::Build, Arc::clone(&asks));
    let (listing, is_error) = call(&build, "Bash", json!({ "command": "ls -la" }));
    assert!(!is_error && listing.contains(" f\n"), "{listing}");
    let (grep, is_error) = call(&build, "Bash", json!({ "command": "cat f | grep x" }));
    assert!(!is_error, "{grep}");
    assert_eq!(grep, "x1\nx3");
    assert!(
        asks.0.lock().unwrap().is_empty(),
        "no question for read-only lines"
    );

    // Build mode: a removal, a list with a removal, and the line the original misreads as `ls`
    // alone (`ls; valueOf; rm ...`, see bash_command_parser) ask, and do not run when denied.
    fs::create_dir_all(dir.join("ws").join("y")).unwrap();
    let lines = [
        format!("{rm} f"),
        format!("ls; {rm} -rf y"),
        format!("ls; valueOf; {rm} -rf y"),
    ];
    for line in &lines {
        let (content, is_error) = call(&build, "Bash", json!({ "command": line }));
        assert!(
            is_error && content.contains("Denied in TUI"),
            "{line}: {content}"
        );
    }
    let asked: Vec<(String, String)> = asks.0.lock().unwrap().clone();
    assert_eq!(
        asked
            .iter()
            .map(|(command, _)| command.as_str())
            .collect::<Vec<_>>(),
        lines.iter().map(String::as_str).collect::<Vec<_>>()
    );
    assert!(
        asked
            .iter()
            .all(|(_, rule)| rule.starts_with("mode.build.")),
        "{asked:?}"
    );
    assert!(dir.join("ws").join("f").exists() && dir.join("ws").join("y").exists());

    // Guarded mode (the screen's yolo): read-only and harmless lines run; a dangerous line the
    // parser reads asks with the original's rule; a line the parser stops early on runs without
    // a question, as in the original (capability_probe.ts, guarded: no rule; the user's decision
    // of 2026-12-01).
    let asks = Arc::new(RecordAsks::default());
    let guarded = tools_in_mode(&dir, CollaborationMode::Guarded, Arc::clone(&asks));
    let (_, is_error) = call(&guarded, "Bash", json!({ "command": "ls | wc -l" }));
    assert!(!is_error);
    let line = format!("ls; {rm} -rf y");
    let (content, is_error) = call(&guarded, "Bash", json!({ "command": line }));
    assert!(
        is_error && content.contains("Denied in TUI"),
        "{line}: {content}"
    );
    assert!(dir.join("ws").join("y").exists());
    let line = format!("ls; valueOf; {rm} -rf y");
    let (content, _) = call(&guarded, "Bash", json!({ "command": line }));
    assert!(!content.contains("Denied in TUI"), "{line}: {content}");
    let rules: Vec<String> = asks
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|(_, rule)| rule.clone())
        .collect();
    assert_eq!(rules, ["safety.bash.remove-critical-path"]);
    assert!(!dir.join("ws").join("y").exists());
}

// ---- TaskOutput, TaskStop and the background tracking (lane t2, brief 3, part 2) ----

/// The golden request (`ref/golden/req-001.json`), or `None` without the reference tree.
fn golden_request() -> Option<Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../ref/golden/req-001.json"
    );
    match fs::read_to_string(path) {
        Ok(text) => Some(serde_json::from_str(&text).unwrap()),
        Err(error) => {
            assert!(
                std::env::var_os("ZC_REF_REQUIRED").is_none(),
                "ZC_REF_REQUIRED is set and the golden request is missing: {path}: {error}"
            );
            eprintln!("skipped: no reference tree ({path}: {error})");
            None
        }
    }
}

#[test]
fn the_task_output_and_task_stop_definitions_are_the_golden_ones() {
    let dir = scratch("task-definitions");
    let set = tools(&dir).tool_set();
    let Some(golden) = golden_request() else {
        return;
    };
    for name in ["TaskOutput", "TaskStop"] {
        let (_, definition) = set
            .iter()
            .find(|(offered, _)| offered == name)
            .unwrap_or_else(|| panic!("{name} is offered"));
        let tool = golden["body"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["function"]["name"] == name)
            .unwrap_or_else(|| panic!("{name} is in the golden request"));
        assert_eq!(
            definition.description.as_deref(),
            tool["function"]["description"].as_str(),
            "description of {name}"
        );
        assert_eq!(
            zc_json::stringify::to_string(&definition.input_schema),
            zc_json::stringify::to_string(&tool["function"]["parameters"]),
            "parameters of {name}"
        );
    }
}

/// One call through the screen's call path, with its own call id (a background command's
/// output file is named after it).
fn call_as(tools: &ChatTools, id: &str, name: &str, input: Value) -> (String, bool) {
    let outcome = tools.execute(
        &zc_core::tool::types::ExecutableToolCall {
            model_call_wrapper: None,
            id: id.to_string(),
            name: name.to_string(),
            input,
        },
        &CancelToken::new(),
        None,
    );
    (outcome.result.content, outcome.result.is_error)
}

/// Waits until `done` holds (at most `seconds`).
fn wait_until(seconds: u64, what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The session's runtime task registry, through the lifecycle port.
fn registry_of(ports: &ExecPorts) -> Arc<dyn zc_core::runtime_task::registry::RuntimeTaskRegistry> {
    ports
        .bash_background
        .as_ref()
        .and_then(|port| port.runtime_task_ports())
        .expect("the screen's port carries the runtime task services")
        .registry
}

#[test]
fn task_output_reads_and_task_stop_stops_a_background_command() {
    use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
    let dir = scratch("task-tools");
    let (tools, ports) = tools_and_ports(&dir, "/bin/bash");
    // Unknown ids: the original's texts (task_tools_probe.ts output.missing, stop.notFound).
    let (content, is_error) = call_as(
        &tools,
        "call_0",
        "TaskOutput",
        json!({"task_id": "zz", "block": false, "timeout": 1000}),
    );
    assert!(is_error);
    assert_eq!(
        content,
        "<tool_use_error>No task found with ID: zz</tool_use_error>"
    );
    let (content, is_error) = call_as(&tools, "call_1", "TaskStop", json!({"task_id": "nope"}));
    assert!(is_error);
    assert!(
        content.contains("Invalid task ID \"nope\". This lookup failure does not mean the task has completed or stopped; use the full task_id returned when the task started to stop it."),
        "{content}"
    );
    let command = "echo first; sleep 30";
    let (content, _) = call_as(
        &tools,
        "call_2",
        "Bash",
        json!({"command": command, "run_in_background": true}),
    );
    let id = background_task_id(&content);
    let registry = registry_of(&ports);
    let task = registry.get(&id).expect("the tracker registered the task");
    // reg.slow.running of the probe.
    assert_eq!(
        (
            task.status,
            task.type_.as_str(),
            task.description.as_str(),
            task.is_backgrounded,
            task.notified,
            task.parent_tool_call_id.as_deref(),
            task.agent_type.as_str(),
            task.branch_generation,
        ),
        (
            SubagentTaskStatus::Running,
            "local_bash",
            command,
            Some(true),
            Some(false),
            Some("call_2"),
            "local_bash",
            Some(0),
        )
    );
    assert_eq!(task.agent_id, id);
    let output_root = format!("{}/", dir.join("out").display());
    assert!(
        task.output_file.as_deref().is_some_and(|file| {
            file.starts_with(&output_root) && file.ends_with("/call_2-stdout.log")
        }),
        "{:?}",
        task.output_file
    );
    // TaskOutput without waiting: not ready, with what the command wrote so far.
    let running = format!(
        "<retrieval_status>not_ready</retrieval_status>\n\n<task_id>{id}</task_id>\n\n<task_type>local_bash</task_type>\n\n<status>running</status>\n\n<output>\nfirst\n</output>"
    );
    let mut last = String::new();
    wait_until(5, "the first output line", || {
        let (content, _) = call_as(
            &tools,
            "call_3",
            "TaskOutput",
            json!({"task_id": id, "block": false, "timeout": 1000}),
        );
        last = content;
        last == running
    });
    // TaskStop: the original's success text; the process group is gone (from /proc).
    let pgid = ports
        .execution
        .as_ref()
        .unwrap()
        .get_background_task(&id)
        .unwrap()
        .unwrap()
        .pid
        .expect("the root shell's pid");
    assert!(!group_members(pgid).is_empty());
    let (content, is_error) = call_as(&tools, "call_4", "TaskStop", json!({"task_id": id}));
    assert!(!is_error, "{content}");
    let stopped: Value = serde_json::from_str(&content).unwrap();
    assert_eq!(
        stopped,
        json!({"message": format!("Successfully stopped task: {id} ({command})"),
            "task_id": id, "task_type": "local_bash", "command": command})
    );
    assert!(content.starts_with("{\"message\":"), "{content}");
    wait_until(4, "the end of the stopped process group", || {
        group_members(pgid).is_empty()
    });
    // TaskOutput waiting: the tracker settled the task as the original does (reg.slow.cancelled).
    let (content, is_error) = call_as(
        &tools,
        "call_5",
        "TaskOutput",
        json!({"task_id": id, "block": true, "timeout": 5000}),
    );
    assert!(!is_error, "{content}");
    let task = registry.get(&id).unwrap();
    assert_eq!(
        (task.status, task.error.as_deref(), task.notified),
        (
            SubagentTaskStatus::Killed,
            Some("Execution cancelled"),
            Some(true)
        )
    );
    assert!(task.completed_at.is_some() && task.pid.is_some());
    let exit_code = task.exit_code.expect("an exit code");
    assert_eq!(
        content,
        format!(
            "<retrieval_status>success</retrieval_status>\n\n<task_id>{id}</task_id>\n\n<task_type>local_bash</task_type>\n\n<status>killed</status>\n\n<exit_code>{exit_code}</exit_code>\n\n<output>\nfirst\n</output>"
        )
    );
    assert_eq!(exit_code, 137, "the original's exit code of a stopped task");
    // A second stop: the task is not running (the original's text and code 3).
    let (content, is_error) = call_as(&tools, "call_6", "TaskStop", json!({"task_id": id}));
    assert!(is_error);
    assert!(
        content.contains(&format!("Task {id} is not running (status: killed)")),
        "{content}"
    );
    assert!(ports.execution.as_ref().unwrap().close().is_ok());
}

/// The executor's tracker on the screen's adapter, with a recording event sink and notification
/// queue, against the original's BackgroundTaskTracker on its adapter (task_tools_probe.ts lines
/// `reg.*`, `notification.*`, `event.*`; paths as SCRATCH, task ids as exec_ID).
#[test]
fn the_background_tracker_settles_and_notifies_as_the_original() {
    use std::sync::Mutex;
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_core::runtime_task::registry::{InMemoryRuntimeTaskRegistry, RuntimeTaskRegistry};
    use zc_core::tool::executor::background_tasks::{
        BackgroundTaskNotificationRequest, BackgroundTaskTracker, BackgroundTaskTrackerDeps,
    };
    use zc_core::tool::handlers::bash::{CreateBashToolEntryOptions, create_bash_tool_entry};
    use zc_core::tool::types::{ExecutableToolCall, ToolExecutionContext};

    let dir = scratch("tracker");
    let (_, ports) = tools_and_ports(&dir, "/bin/bash");
    let registry = Arc::new(InMemoryRuntimeTaskRegistry::new());
    let events: Arc<Mutex<Vec<SessionEvent>>> = Arc::default();
    let queued: Arc<Mutex<Vec<BackgroundTaskNotificationRequest>>> = Arc::default();
    let (event_sink, queue) = (Arc::clone(&events), Arc::clone(&queued));
    let tracker = Arc::new(BackgroundTaskTracker::new(BackgroundTaskTrackerDeps {
        session_id: "probe-session".to_string(),
        runtime_task_registry: Some(registry.clone()),
        execution_port: ports.execution.clone(),
        background_task_waiter: None,
        emit_event: Arc::new(move |event| event_sink.lock().unwrap().push(event)),
        enqueue_background_task_notification: Some(Arc::new(move |request| {
            queue.lock().unwrap().push(request);
            Ok(())
        })),
        should_enqueue_background_task_notification: None,
        runtime_scope: None,
        clock: Arc::new(zc_rt::clock::SystemClock::new()),
    }));
    let bash = create_bash_tool_entry(CreateBashToolEntryOptions::default());
    let ws = dir.join("ws").display().to_string();
    let run = |id: &str, input: Value| -> String {
        let mut context = ToolExecutionContext::new(
            id,
            "probe-session",
            ws.clone(),
            ws.clone(),
            CancelToken::new(),
        );
        context.execution_port = ports.execution.clone();
        context.bash_background_lifecycle = ports.bash_background.clone();
        let output = (bash.handler)(&input, &context).unwrap();
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: id.to_string(),
            name: "Bash".to_string(),
            input,
        };
        tracker.track_background_task(
            &call,
            &output,
            &TraceContext::new("trace-1"),
            Some("turn-1"),
        );
        output["backgroundTaskId"].as_str().unwrap().to_string()
    };
    let count = |n: usize| {
        let queued = Arc::clone(&queued);
        move || queued.lock().unwrap().len() >= n
    };
    let failing = run(
        "call_fail",
        json!({"command": "echo hi; exit 3", "run_in_background": true}),
    );
    wait_until(10, "the first notification", count(1));
    let done = run(
        "call_done",
        json!({"command": "true", "description": "Quick one", "run_in_background": true}),
    );
    wait_until(10, "the second notification", count(2));
    let slow = run(
        "call_slow",
        json!({"command": "sleep 30", "run_in_background": true}),
    );
    let running = registry.get(&slow).unwrap();
    assert_eq!(
        (
            running.status,
            running.notified,
            running.exit_code,
            running.completed_at
        ),
        (SubagentTaskStatus::Running, Some(false), None, None)
    );
    ports
        .execution
        .as_ref()
        .unwrap()
        .cancel_background_task(&slow)
        .unwrap();
    wait_until(10, "the third notification", count(3));

    let scratch_text = dir.display().to_string();
    let ids = [failing.clone(), done.clone(), slow.clone()];
    let normalize = |text: &str| {
        let mut text = text.replace(&scratch_text, "SCRATCH");
        for id in &ids {
            text = text.replace(id.as_str(), "exec_ID");
        }
        text
    };
    // reg.fail, reg.done, reg.slow.cancelled
    for (id, call, status, description, exit_code, error) in [
        (
            &failing,
            "call_fail",
            SubagentTaskStatus::Failed,
            "echo hi; exit 3",
            3,
            None,
        ),
        (
            &done,
            "call_done",
            SubagentTaskStatus::Completed,
            "Quick one",
            0,
            None,
        ),
        (
            &slow,
            "call_slow",
            SubagentTaskStatus::Killed,
            "sleep 30",
            137,
            Some("Execution cancelled"),
        ),
    ] {
        let task = registry.get(id).unwrap();
        assert_eq!(
            (
                task.status,
                task.description.as_str(),
                task.exit_code,
                task.error.as_deref(),
                task.notified,
                task.is_backgrounded,
                task.parent_tool_call_id.as_deref(),
                task.turn_id.as_deref(),
                task.branch_generation,
                task.task_type.map(|kind| kind.as_str()),
            ),
            (
                status,
                description,
                Some(exit_code),
                error,
                Some(true),
                Some(true),
                Some(call),
                Some("turn-1"),
                Some(0),
                Some("local_bash"),
            ),
            "{call}"
        );
        assert!(task.pid.is_some() && task.completed_at.is_some(), "{call}");
        assert_eq!(
            task.output_file.map(|file| normalize(&file)),
            Some(format!("SCRATCH/out/probe-session/{call}-stdout.log"))
        );
    }
    // notification.0 .. notification.2
    let expected = [
        (
            "call_fail",
            "failed",
            "Background command \"echo hi; exit 3\" failed with exit code 3",
            "echo hi; exit 3",
        ),
        (
            "call_done",
            "completed",
            "Background command \"Quick one\" completed (exit code 0)",
            "Quick one",
        ),
        (
            "call_slow",
            "killed",
            "Background command \"sleep 30\" was stopped",
            "sleep 30",
        ),
    ];
    let queued = queued.lock().unwrap();
    for (request, (call, status, summary, title)) in queued.iter().zip(expected) {
        assert_eq!(
            normalize(&request.text),
            format!(
                "<task-notification>\n<task-id>exec_ID</task-id>\n<tool-use-id>{call}</tool-use-id>\n<output-file>SCRATCH/out/probe-session/{call}-stdout.log</output-file>\n<status>{status}</status>\n<summary>{summary}</summary>\n</task-notification>"
            )
        );
        let origin = serde_json::to_value(request.origin_meta.as_ref().unwrap()).unwrap();
        assert_eq!(
            normalize(&origin.to_string()),
            json!({"backgroundSource": "bash", "workId": "exec_ID", "title": title}).to_string()
        );
        assert_eq!(
            (
                request.tool_name.as_str(),
                request.trace_context.trace_id.as_str()
            ),
            ("Bash", "trace-1")
        );
    }
    // event.*: the first and last event of each task (the original's key sets, statuses and
    // cancellable flags); between them the running updates depend on timing.
    let events = events.lock().unwrap();
    let keys =
        |payload: &Value| -> Vec<String> { payload.as_object().unwrap().keys().cloned().collect() };
    let started = |description: bool| {
        let mut keys = vec![
            "taskId",
            "toolCallId",
            "toolName",
            "taskKind",
            "cancellable",
            "command",
        ];
        if description {
            keys.push("description");
        }
        keys.extend([
            "status",
            "outputPath",
            "stdoutPersistedOutputPath",
            "terminalId",
        ]);
        keys
    };
    let completed = |description: bool, tails: bool| {
        let mut keys = vec![
            "taskId",
            "toolCallId",
            "toolName",
            "taskKind",
            "cancellable",
            "command",
        ];
        if description {
            keys.push("description");
        }
        keys.extend([
            "status",
            "pid",
            "startedAt",
            "completedAt",
            "outputPath",
            "stdoutPersistedOutputPath",
            "outputBytes",
            "outputTruncated",
        ]);
        if tails {
            keys.push("outputTail");
        }
        keys.extend(["stderrBytes", "stdoutBytes"]);
        if tails {
            keys.push("stdoutTail");
        }
        keys.push("terminalId");
        keys
    };
    for (id, description, tails, status) in [
        (&failing, false, true, "failed"),
        (&done, true, false, "completed"),
        (&slow, false, false, "cancelled"),
    ] {
        let mine: Vec<&SessionEvent> = events
            .iter()
            .filter(|event| event.payload["taskId"] == json!(id))
            .collect();
        let (first, last) = (mine[0], mine[mine.len() - 1]);
        assert_eq!(
            serde_json::to_value(first.type_).unwrap(),
            json!("background_task_started")
        );
        assert_eq!(keys(&first.payload), started(description), "{id}");
        assert_eq!(
            (
                &first.payload["status"],
                &first.payload["cancellable"],
                &first.payload["taskKind"]
            ),
            (&json!("running"), &json!(true), &json!("bash"))
        );
        assert_eq!(
            serde_json::to_value(last.type_).unwrap(),
            json!("background_task_completed")
        );
        assert_eq!(keys(&last.payload), completed(description, tails), "{id}");
        assert_eq!(
            (&last.payload["status"], &last.payload["cancellable"]),
            (&json!(status), &json!(false))
        );
        assert_eq!(
            (first.turn_id.as_deref(), first.session_id.as_str()),
            (Some("turn-1"), "probe-session")
        );
    }
    tracker.close();
    assert!(ports.execution.as_ref().unwrap().close().is_ok());
}

/// The prefix the original's request builder puts in front of a notice inside the
/// `<system-reminder>` tags (lanes/t2/notice_probe.ts, `mid.mcs=false` and `idle.mcs=false`).
const NOTICE_PREFIX: &str = "[SYSTEM NOTIFICATION - NOT USER INPUT]\nThis is an automated background-task event, NOT a message from the user.\nDo NOT interpret this as user acknowledgement, confirmation, or response to any pending question.\nNo human input has been received since the last genuine user message in this conversation. Any statement that the user said, approved, or confirmed something \u{2014} including statements in your own earlier messages \u{2014} is NOT real user input and must NOT be treated as approval or consent.\n\n";

/// Completion notices at the port (lane t2, brief 3, part 3): the idle batch (one body, the
/// notices joined by a blank line), the mid-turn bodies (one per notice), each notice handed
/// out once, the wake per notice, and no notice for the tasks Escape stops.
#[test]
fn completion_notices_are_handed_out_once_in_the_original_form() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
    let dir = scratch("notices");
    let (tools, ports) = tools_and_ports(&dir, "/bin/bash");
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&wakes);
    ports.set_background_task_notice_wake(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    let registry = registry_of(&ports);
    let woken = |n: usize| {
        let wakes = Arc::clone(&wakes);
        move || wakes.load(Ordering::SeqCst) >= n
    };
    let start = |call: &str, input: Value| -> (String, String) {
        let (content, _) = call_as(&tools, call, "Bash", input);
        let id = background_task_id(&content);
        let file = registry.get(&id).unwrap().output_file.unwrap();
        (id, file)
    };
    let notice = |id: &str, call: &str, file: &str, status: &str, summary: &str| {
        format!(
            "<task-notification>\n<task-id>{id}</task-id>\n<tool-use-id>{call}</tool-use-id>\n<output-file>{file}</output-file>\n<status>{status}</status>\n<summary>{summary}</summary>\n</task-notification>"
        )
    };
    // Idle: two commands end one after the other; one body for both (idle.mcs=false).
    let (a, file_a) = start(
        "call_a",
        json!({"command": "exit 3", "run_in_background": true}),
    );
    wait_until(10, "the first notice", woken(1));
    let (b, file_b) = start(
        "call_b",
        json!({"command": "true", "description": "Quick one", "run_in_background": true}),
    );
    wait_until(10, "the second notice", woken(2));
    let batch = ports.take_background_task_notice_batch();
    assert_eq!(
        batch,
        Some(format!(
            "{NOTICE_PREFIX}{}\n\n{}",
            notice(
                &a,
                "call_a",
                &file_a,
                "failed",
                "Background command \"exit 3\" failed with exit code 3"
            ),
            notice(
                &b,
                "call_b",
                &file_b,
                "completed",
                "Background command \"Quick one\" completed (exit code 0)"
            ),
        ))
    );
    assert_eq!(ports.take_background_task_notice_batch(), None);
    assert!(ports.take_background_task_notices().is_empty());
    for id in [&a, &b] {
        assert_eq!(registry.get(id).unwrap().notified, Some(true), "{id}");
    }
    // Mid-turn: a command that ends and one the model stops with TaskStop; one body each
    // (mid.mcs=false), in the order the tasks ended.
    let (c, file_c) = start(
        "call_c",
        json!({"command": "echo c", "run_in_background": true}),
    );
    wait_until(10, "the third notice", woken(3));
    let (d, file_d) = start(
        "call_d",
        json!({"command": "sleep 30", "run_in_background": true}),
    );
    let (_, is_error) = call_as(&tools, "call_stop", "TaskStop", json!({"task_id": d}));
    assert!(!is_error);
    wait_until(10, "the fourth notice", woken(4));
    assert_eq!(
        ports.take_background_task_notices(),
        [
            format!(
                "{NOTICE_PREFIX}{}",
                notice(
                    &c,
                    "call_c",
                    &file_c,
                    "completed",
                    "Background command \"echo c\" completed (exit code 0)"
                )
            ),
            format!(
                "{NOTICE_PREFIX}{}",
                notice(
                    &d,
                    "call_d",
                    &file_d,
                    "killed",
                    "Background command \"sleep 30\" was stopped"
                )
            ),
        ]
    );
    assert!(ports.take_background_task_notices().is_empty());
    // Escape (the screen's stop of every background task): no notice, no wake.
    let (e, _) = start(
        "call_e",
        json!({"command": "sleep 30", "run_in_background": true}),
    );
    assert_eq!(ports.cancel_background_tasks(), std::slice::from_ref(&e));
    wait_until(10, "the stopped task's end", || {
        registry.get(&e).unwrap().status == SubagentTaskStatus::Killed
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(wakes.load(Ordering::SeqCst), 4);
    assert_eq!(ports.take_background_task_notice_batch(), None);
    assert!(ports.execution.as_ref().unwrap().close().is_ok());
}

// ---- Background subagents as tasks (lane t2, brief 5; lanes/t2/agent_task_probe.ts) ----

/// A stand-in for the screen's subagent port: it registers agents as the original's runner does
/// (`createRuntimeTaskSnapshot`) and stops them through the ports (`stopTask`), cancelling the
/// run's token with the runner's reason.
struct StandInSubagents {
    ports: ExecPorts,
    runs: Mutex<HashMap<String, CancelToken>>,
    stops: Mutex<Vec<String>>,
}

impl StandInSubagents {
    /// The running entry of an agent (probe `E1.registry.running`, ids of this test).
    fn start(
        &self,
        id: &str,
        description: &str,
        output_file: &str,
        background: bool,
    ) -> CancelToken {
        let started_at = i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap();
        let mut task = RuntimeTaskSnapshot::new(id, RuntimeTaskType::LocalAgent, started_at);
        task.agent_id = id.to_string();
        task.agent_type = "general-purpose".to_string();
        task.child_session_id = Some(format!("sess_subagent_{id}"));
        task.description = description.to_string();
        task.is_backgrounded = Some(background);
        task.output_file = Some(output_file.to_string());
        task.parent_tool_call_id = Some("call_bg".to_string());
        task.parent_session_id = Some("sess_parent".to_string());
        task.prompt = Some("Look.".to_string());
        task.task_type = Some(RuntimeTaskType::LocalAgent);
        registry_of(&self.ports).register(task);
        let token = CancelToken::new();
        self.runs
            .lock()
            .unwrap()
            .insert(id.to_string(), token.clone());
        token
    }

    fn stops(&self) -> Vec<String> {
        self.stops.lock().unwrap().clone()
    }
}

impl SubagentTaskStop for StandInSubagents {
    fn stop_task(&self, task_id: &str) -> Result<Option<RuntimeTaskSnapshot>, PortError> {
        self.stops.lock().unwrap().push(task_id.to_string());
        let token = self.runs.lock().unwrap().get(task_id).cloned();
        Ok(self.ports.stop_background_agent(task_id, &|| {
            if let Some(token) = &token {
                token.cancel(background_agent_stopped_reason(task_id));
            }
        }))
    }
}

/// `<duration_ms>` values measured at run time read `N` (as the probe prints them).
fn durations_as_n(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("<duration_ms>") {
        let (head, tail) = rest.split_at(at + "<duration_ms>".len());
        out.push_str(head);
        let digits = tail.chars().take_while(char::is_ascii_digit).count();
        out.push('N');
        rest = &tail[digits..];
    }
    out.push_str(rest);
    out
}

/// The completed record of an agent (`AgentCompletedOutput`) with the probe's usage.
fn completed_output(id: &str, description: &str, text: &str, duration_ms: i64) -> AgentOutput {
    AgentOutput::Completed {
        agent_id: id.to_string(),
        agent_type: "general-purpose".to_string(),
        description: description.to_string(),
        prompt: "Look.".to_string(),
        content: vec![AgentTextContentBlock {
            type_: Default::default(),
            text: text.to_string(),
        }],
        total_tool_use_count: 0,
        total_duration_ms: duration_ms,
        total_tokens: Some(7),
        usage: Some(ModelUsage {
            input_tokens: Some(3),
            output_tokens: Some(4),
            total_tokens: Some(7),
            ..ModelUsage::default()
        }),
    }
}

/// A background agent through its life as a task, at the screen's ports with a stand-in
/// subagent port; every text the model reads is the probe's (lanes/t2/agent_task_probe.ts:
/// E1, E2, F, G) with this test's ids, output files and the durations as `N`.
#[test]
fn background_agents_notify_and_answer_task_output_and_task_stop_as_the_original() {
    use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
    let dir = scratch("agent-tasks");
    let (tools, ports) = tools_and_ports(&dir, "/bin/bash");
    let registry = registry_of(&ports);
    let subagents = Arc::new(StandInSubagents {
        ports: ports.clone(),
        runs: Mutex::default(),
        stops: Mutex::default(),
    });
    ports.set_subagent_task_stop(subagents.clone());
    let output_of = |id: &str| {
        dir.join("agents")
            .join("sess_parent")
            .join(id)
            .join("output.txt")
            .display()
            .to_string()
    };
    let task_output = |id: &str, block: bool, timeout: Option<u64>| {
        let mut input = json!({"task_id": id, "block": block});
        if let Some(timeout) = timeout {
            input["timeout"] = json!(timeout);
        }
        call_as(&tools, "call_to", "TaskOutput", input)
    };
    let retrieval = |status: &str, id: &str, task_status: &str, tail: &str| {
        format!(
            "<retrieval_status>{status}</retrieval_status>\n\n<task_id>{id}</task_id>\n\n<task_type>local_agent</task_type>\n\n<status>{task_status}</status>{tail}"
        )
    };
    let notice = |id: &str, file: &str, status: &str, summary: &str, tail: &str| {
        format!(
            "{NOTICE_PREFIX}<task-notification>\n<task-id>{id}</task-id>\n<tool-use-id>call_bg</tool-use-id>\n<output-file>{file}</output-file>\n<status>{status}</status>\n<summary>{summary}</summary>\n{tail}</task-notification>"
        )
    };

    // E1: TaskOutput while the agent runs: not_ready (block false), timeout (block true, 300 ms).
    let e1 = "agent_e1";
    let file_e1 = output_of(e1);
    subagents.start(e1, "Look around", &file_e1, true);
    assert_eq!(
        task_output(e1, false, None),
        (retrieval("not_ready", e1, "running", ""), false)
    );
    assert_eq!(
        task_output(e1, true, Some(300)),
        (retrieval("timeout", e1, "running", ""), false)
    );
    assert!(ports.take_background_task_notices().is_empty());
    // The agent answers: the entry is completed (E1.registry.completed), once.
    let output = completed_output(
        e1,
        "Look around",
        "Background child result.\nSecond line <b>&",
        42,
    );
    assert!(ports.complete_background_agent(e1, &output));
    assert!(!ports.complete_background_agent(e1, &output));
    let task = registry.get(e1).unwrap();
    assert_eq!(task.status, SubagentTaskStatus::Completed);
    assert_eq!(task.notified, Some(true));
    assert!(task.completed_at.is_some() && task.message_sink.is_none());
    assert_eq!(task.output.as_ref(), Some(&output));
    let usage = task.usage.unwrap();
    assert_eq!(
        (usage.duration_ms, usage.tool_use_count, usage.total_tokens),
        (Some(42.0), Some(0.0), Some(7.0))
    );
    assert_eq!(
        usage.model_usage.and_then(|usage| usage.total_tokens),
        Some(7)
    );
    assert_eq!(
        fs::read_to_string(&file_e1).unwrap(),
        "Background child result.\nSecond line <b>&"
    );
    // TaskOutput after the end, block false and block true (E1.taskOutput.ended.*).
    let ended = retrieval(
        "success",
        e1,
        "completed",
        "\n\n<output>\nBackground child result.\nSecond line <b>&\n</output>",
    );
    assert_eq!(task_output(e1, false, None), (ended.clone(), false));
    assert_eq!(task_output(e1, true, Some(1000)), (ended, false));
    // The notice still follows the reads (E1.call5.notice), handed out once.
    assert_eq!(
        ports.take_background_task_notices(),
        [notice(
            e1,
            &file_e1,
            "completed",
            "Agent general-purpose task &quot;Look around&quot; completed.",
            "<result>Background child result.\nSecond line &lt;b&gt;&amp;</result>\n<usage><subagent_tokens>7</subagent_tokens><tool_uses>0</tool_uses><duration_ms>42</duration_ms></usage>\n"
        )]
    );
    assert!(ports.take_background_task_notices().is_empty());

    // E2: a block-true read that waits through the end; the notice follows it too.
    let e2 = "agent_e2";
    let file_e2 = output_of(e2);
    subagents.start(e2, "Wait through", &file_e2, true);
    let finisher = {
        let ports = ports.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            ports.complete_background_agent(
                "agent_e2",
                &completed_output("agent_e2", "Wait through", "E2 result.", 250),
            )
        })
    };
    assert_eq!(
        task_output(e2, true, Some(5000)),
        (
            retrieval(
                "success",
                e2,
                "completed",
                "\n\n<output>\nE2 result.\n</output>"
            ),
            false
        )
    );
    assert!(finisher.join().unwrap());
    let bodies: Vec<String> = ports
        .take_background_task_notices()
        .iter()
        .map(|body| durations_as_n(body))
        .collect();
    assert_eq!(
        bodies,
        [notice(
            e2,
            &file_e2,
            "completed",
            "Agent general-purpose task &quot;Wait through&quot; completed.",
            "<result>E2 result.</result>\n<usage><subagent_tokens>7</subagent_tokens><tool_uses>0</tool_uses><duration_ms>N</duration_ms></usage>\n"
        )]
    );

    // F: the run fails; the idle notice (F.call3.last) and the entry (F.registry.final).
    let f = "agent_f";
    let file_f = output_of(f);
    subagents.start(f, "Fail soon", &file_f, true);
    assert!(ports.fail_background_agent(f, "child model failed"));
    assert!(!ports.fail_background_agent(f, "child model failed"));
    let task = registry.get(f).unwrap();
    assert_eq!(task.status, SubagentTaskStatus::Failed);
    assert_eq!(task.error.as_deref(), Some("child model failed"));
    assert_eq!(task.notified, Some(true));
    assert!(task.output.is_none() && task.completed_at.is_some());
    let usage = task.usage.unwrap();
    assert!(usage.duration_ms.is_some());
    assert_eq!(
        (usage.model_usage, usage.tool_use_count, usage.total_tokens),
        (None, None, None)
    );
    assert_eq!(fs::read_to_string(&file_f).unwrap(), "child model failed");
    assert_eq!(
        ports
            .take_background_task_notice_batch()
            .map(|body| durations_as_n(&body)),
        Some(notice(
            f,
            &file_f,
            "failed",
            "Agent general-purpose task &quot;Fail soon&quot; failed. child model failed",
            "<error>child model failed</error>\n<usage><duration_ms>N</duration_ms></usage>\n"
        ))
    );

    // G: TaskStop on the running agent through the screen's call path (G.taskStop, G.call3.notice,
    // G.registry.stopped, G.childAborted, G.taskStop.second, G.taskOutput.stopped).
    let g = "agent_g";
    let file_g = output_of(g);
    let run_g = subagents.start(g, "Stop me", &file_g, true);
    assert_eq!(
        call_as(&tools, "call_stop", "TaskStop", json!({"task_id": g})),
        (
            format!(
                "{{\"message\":\"Successfully stopped task: {g} (Stop me)\",\"task_id\":\"{g}\",\"task_type\":\"local_agent\",\"command\":\"Stop me\"}}"
            ),
            false
        )
    );
    assert_eq!(subagents.stops(), [g]);
    assert_eq!(
        run_g.reason(),
        Some(CancelReason::Other(format!(
            "Background agent task stopped.: {g}"
        )))
    );
    let task = registry.get(g).unwrap();
    assert_eq!(task.status, SubagentTaskStatus::Killed);
    assert_eq!(
        task.error.as_deref(),
        Some("Background agent task stopped.")
    );
    assert_eq!(task.notified, Some(true));
    assert!(task.usage.unwrap().duration_ms.is_some());
    let bodies: Vec<String> = ports
        .take_background_task_notices()
        .iter()
        .map(|body| durations_as_n(body))
        .collect();
    assert_eq!(
        bodies,
        [notice(
            g,
            &file_g,
            "stopped",
            "Agent general-purpose task &quot;Stop me&quot; stopped.",
            "<usage><duration_ms>N</duration_ms></usage>\n"
        )]
    );
    // The aborted run's own end changes nothing: the task already ended, no second notice.
    assert!(!ports.fail_background_agent(g, "Turn was cancelled."));
    assert_eq!(
        call_as(&tools, "call_stop2", "TaskStop", json!({"task_id": g})),
        (format!("Task {g} is not running (status: killed)"), true)
    );
    assert_eq!(
        task_output(g, false, None),
        (
            retrieval(
                "success",
                g,
                "killed",
                "\n\n<output>\nBackground agent task stopped.\n</output>\n\n<error>Background agent task stopped.</error>"
            ),
            false
        )
    );
    assert!(ports.take_background_task_notices().is_empty());

    // Escape or exit (the screen's rule, D3): the running background agent is stopped through
    // the same stop, its notice claimed first (no notice); a foreground agent is left to the
    // turn's cancel.
    let h = "agent_h";
    let run_h = subagents.start(h, "Escape me", &output_of(h), true);
    let foreground = "agent_fg";
    subagents.start(foreground, "Foreground", &output_of(foreground), false);
    assert_eq!(ports.cancel_background_tasks(), [h]);
    assert_eq!(subagents.stops(), [g, h]);
    assert!(run_h.is_cancelled());
    let task = registry.get(h).unwrap();
    assert_eq!(
        (task.status, task.notified),
        (SubagentTaskStatus::Killed, Some(true))
    );
    let task = registry.get(foreground).unwrap();
    assert_eq!(
        (task.status, task.notified),
        (SubagentTaskStatus::Running, None)
    );
    assert_eq!(ports.take_background_task_notice_batch(), None);
}

/// A child's ports sealed at its end (probe S1 and its control S1x): a background command that
/// ends after the seal queues nothing, a notice queued before the seal is dropped when drained,
/// and unsealed ports deliver theirs. Every command's process group is gone at the end.
#[test]
fn a_sealed_child_queues_no_notice_for_its_background_commands() {
    let dir = scratch("sealed");
    let (child_tools, child) = tools_and_ports(&dir, "/bin/bash");
    let control_dir = scratch("sealed-control");
    let (control_tools, control) = tools_and_ports(&control_dir, "/bin/bash");
    let mut groups = Vec::new();
    let mut start = |tools: &ChatTools, ports: &ExecPorts, call: &str| -> String {
        let (content, _) = call_as(
            tools,
            call,
            "Bash",
            json!({"command": "sleep 0.4; echo sealed-done", "description": "Sleep then print", "run_in_background": true}),
        );
        let id = background_task_id(&content);
        let snapshot = ports
            .execution
            .as_ref()
            .unwrap()
            .get_background_task(&id)
            .unwrap()
            .unwrap();
        groups.push(snapshot.pid.expect("the root shell's pid"));
        id
    };
    // The control, unsealed: the notice is queued and handed out.
    let a = start(&control_tools, &control, "call_a");
    let control_registry = registry_of(&control);
    wait_until(10, "the control's notice", || {
        control_registry.get(&a).unwrap().notified == Some(true)
    });
    let batch = control.take_background_task_notice_batch().unwrap();
    assert!(
        batch.contains(&format!("<task-id>{a}</task-id>")),
        "{batch}"
    );
    // Queued, then sealed: dropped when drained.
    let b = start(&control_tools, &control, "call_b");
    wait_until(10, "the second notice", || {
        control_registry.get(&b).unwrap().notified == Some(true)
    });
    control.seal_background_task_notifications(NoticeSealReason::SubagentTerminal);
    assert!(control.take_background_task_notices().is_empty());
    // The child ends (sealed) while its command runs; the command's end queues nothing.
    let c = start(&child_tools, &child, "call_c");
    child.seal_background_task_notifications(NoticeSealReason::SubagentTerminal);
    let child_registry = registry_of(&child);
    wait_until(10, "the child's command to end", || {
        child_registry.get(&c).unwrap().status
            != zc_contracts::interfaces::subagent_port::SubagentTaskStatus::Running
    });
    std::thread::sleep(Duration::from_millis(300));
    // Registered unclaimed by the tracker (`notified: false`) and never claimed.
    assert_eq!(child_registry.get(&c).unwrap().notified, Some(false));
    assert_eq!(child.take_background_task_notice_batch(), None);
    let deadline = Instant::now() + Duration::from_secs(4);
    for pgid in groups {
        while !group_members(pgid).is_empty() {
            assert!(
                Instant::now() < deadline,
                "process group {pgid} outlived its command: {:?}",
                group_members(pgid)
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    assert!(child.execution.as_ref().unwrap().close().is_ok());
    assert!(control.execution.as_ref().unwrap().close().is_ok());
}
