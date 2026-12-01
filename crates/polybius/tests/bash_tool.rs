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
    let mut session = ChatSession::new(root.to_str().unwrap());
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
    let mut session = ChatSession::new(dir.join("ws").to_str().unwrap());
    session.set_mode(mode);
    let options = NodeExecutionAdapterOptions {
        output_root_dir: Some(dir.join("out").display().to_string()),
        cwd_capture_dir: Some(dir.join("cwd").display().to_string()),
        process_env: Some(child_env(dir, "/bin/bash")),
        ..NodeExecutionAdapterOptions::default()
    };
    session.exec = ExecPorts {
        execution: Some(Arc::new(NodeExecutionAdapter::new(options))),
        bash_background: None,
    };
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

    // Guarded mode (the screen's yolo): read-only and harmless lines run; the dangerous ones
    // ask with the original's rule; the misread line asks with the port's rule.
    let asks = Arc::new(RecordAsks::default());
    let guarded = tools_in_mode(&dir, CollaborationMode::Guarded, Arc::clone(&asks));
    let (_, is_error) = call(&guarded, "Bash", json!({ "command": "ls | wc -l" }));
    assert!(!is_error);
    for line in [
        format!("ls; {rm} -rf y"),
        format!("ls; valueOf; {rm} -rf y"),
    ] {
        let (content, is_error) = call(&guarded, "Bash", json!({ "command": line }));
        assert!(
            is_error && content.contains("Denied in TUI"),
            "{line}: {content}"
        );
    }
    let rules: Vec<String> = asks
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|(_, rule)| rule.clone())
        .collect();
    assert_eq!(
        rules,
        [
            "safety.bash.remove-critical-path",
            "safety.bash.unread-command"
        ]
    );
    assert!(dir.join("ws").join("y").exists());
}
