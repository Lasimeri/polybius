//! The harness logic of this crate against the command line tool of XKS-Memory itself: the same
//! turns stored by `xksm turn` in one scratch root and by `Harness::turn` in another must give
//! the same session files, the same recalled context (`xksm context`), the same ledger lines and
//! the same answers of the memory tools (`xksm mcp`: search, recall, sessions).
//!
//! The tool is found through `XKSM_BIN`, `~/.local/bin/xksm` or `PATH`. Where it is not
//! installed the comparison is skipped with a note, except when `XKSM_CLI_REQUIRED` is set.
//! The tool runs with `XKSM_HOME` in the scratch directory, without a configuration of its own
//! (`XKSM_CONFIG` and `XDG_CONFIG_HOME` removed) and without the xks-id screening daemon
//! (`XKSID_DISABLE=1`), and it starts no background rebuild (`XKSM_NO_BG_BUILD=1`; the crate never
//! does), so both stores are rebuilt at the same turns: after an answer.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use xksm::harness::{Harness, Role, Scope};

const HARNESS: &str = "polybius";

fn tool() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = std::env::var_os("XKSM_BIN") {
        candidates.push(PathBuf::from(path));
    }
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join(".local/bin/xksm"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|dir| dir.join("xksm")));
    }
    let found = candidates.into_iter().find(|path| path.is_file());
    if found.is_none() {
        assert!(
            std::env::var_os("XKSM_CLI_REQUIRED").is_none(),
            "XKSM_CLI_REQUIRED is set and no xksm tool was found"
        );
        eprintln!("skipped: the xksm command line tool is not installed");
    }
    found
}

fn scratch(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("the test executable has a path");
    let dir = exe
        .parent()
        .expect("the test executable lives in a directory")
        .join(format!("xksm-cli-scratch-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch directory");
    dir
}

/// Runs the tool on `root` with `input` on its standard input and returns its standard output.
fn run(tool: &Path, root: &Path, args: &[&str], input: &str) -> String {
    let mut child = Command::new(tool)
        .args(args)
        .env("XKSM_HOME", root)
        .env("XKSID_DISABLE", "1")
        .env("XKSM_NO_BG_BUILD", "1")
        .env_remove("XKSM_STORE")
        .env_remove("XKSM_CONFIG")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_STATE_HOME")
        .env_remove("XKSM_PAUSE")
        .env_remove("XKSM_MIRROR")
        .env_remove("XKSM_RECALL_K")
        .env_remove("XKSM_CONTEXT_CHARS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the tool starts");
    child
        .stdin
        .take()
        .expect("standard input")
        .write_all(input.as_bytes())
        .expect("the input is written");
    let output = child.wait_with_output().expect("the tool ends");
    assert!(
        output.status.success(),
        "xksm {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Every file under `dir`, by its path relative to `dir`.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).expect("directory").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let name = path
                    .strip_prefix(base)
                    .expect("below the base")
                    .to_string_lossy()
                    .into_owned();
                out.insert(name, std::fs::read(&path).expect("file"));
            }
        }
    }
    let mut out = BTreeMap::new();
    if dir.is_dir() {
        walk(dir, dir, &mut out);
    }
    out
}

/// The ledger lines of a root without their time field (`"ts_us":N,`), file by file.
fn ledger(root: &Path) -> BTreeMap<String, String> {
    files(&root.join(".ledger"))
        .into_iter()
        .map(|(name, bytes)| {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let lines: Vec<String> = text
                .lines()
                .map(|line| {
                    let start = line.find("\"ts_us\":").expect("a ledger line has a time");
                    let end = start + line[start..].find(',').expect("a field follows");
                    format!("{}{}", &line[..start], &line[end + 1..])
                })
                .collect();
            (name, lines.join("\n"))
        })
        .collect()
}

/// The text of the first `"text":"..."` string of a JSON-RPC answer, decoded.
fn mcp_text(answer: &str) -> String {
    let start = answer.find("\"text\":\"").expect("the answer holds a text") + 8;
    let mut out = String::new();
    let mut chars = answer[start..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return out,
            '\\' => match chars.next().expect("an escape") {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'u' => {
                    let code: String = chars.by_ref().take(4).collect();
                    let unit = u32::from_str_radix(&code, 16).expect("hex");
                    out.push(char::from_u32(unit).unwrap_or('\u{fffd}'));
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    panic!("the text string ends: {answer}");
}

/// One memory tool of `xksm mcp`, answered on `root`.
fn mcp(tool_path: &Path, root: &Path, name: &str, arguments: &str) -> String {
    let request = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{{\"name\":\"{name}\",\"arguments\":{arguments}}}}}\n"
    );
    mcp_text(&run(
        tool_path,
        root,
        &["mcp", "--harness", HARNESS],
        &request,
    ))
}

#[test]
fn the_same_turns_give_the_same_files_and_the_same_recall_as_the_tool() {
    let Some(tool) = tool() else {
        return;
    };
    let by_tool = scratch("tool").join("root");
    let by_crate = scratch("crate").join("root");
    let start = 1_795_000_000_000_000_i64;
    let turns: [(Role, &str, &str, &str); 13] = [
        (
            Role::User,
            "sess-aaaaaaaa1",
            "/work/project",
            "How is the lattice code of a vector rotated?",
        ),
        (
            Role::Assistant,
            "sess-aaaaaaaa1",
            "/work/project",
            "The lattice code is rotated by the kernel table.\n\nThe scale is kept beside it.",
        ),
        (
            Role::ToolUse,
            "sess-aaaaaaaa1",
            "/work/project",
            "Bash\nls lattice/",
        ),
        (
            Role::ToolResult,
            "sess-aaaaaaaa1",
            "/work/project",
            "kernels.c\nsearch.c",
        ),
        (
            Role::Thinking,
            "sess-aaaaaaaa1",
            "/work/project",
            "The user wants the rotation of lattice codes.",
        ),
        (
            Role::ToolUse,
            "sess-aaaaaaaa1",
            "/work/project",
            "tool call: Edit\nfn rotate_lattice(code: &mut [i8], table: &Kernel) {\n    for c in code.iter_mut() { *c = table.map(*c); }\n}\n",
        ),
        (
            Role::User,
            "sess-bbbbbbbb2",
            "/work/project",
            "Where does the memory store keep its session files?",
        ),
        (
            Role::Assistant,
            "sess-bbbbbbbb2",
            "/work/project",
            "Under the memory root, one folder per session, one file per turn.",
        ),
        (
            Role::Note,
            "sess-bbbbbbbb2",
            "/work/project",
            "The lattice rotation table lives in kernels.c beside the search code.",
        ),
        (
            Role::User,
            "sess-cccccccc3",
            "/work/other",
            "Which kernel table rotates the lattice code in the other project?",
        ),
        (
            Role::Assistant,
            "sess-cccccccc3",
            "/work/other",
            "In the other project the rotation of the lattice code is done by a second table. \
             It was measured once and kept. The old table was slower by a wide margin, so the \
             new table replaced it everywhere the lattice code is rotated, in the search and in \
             the kernels, and the rotation of a vector now takes one pass over its code instead \
             of two passes over the scale and the code, which was the cost the old design paid \
             for keeping the scale apart from the code of the lattice in every vector it held.",
        ),
        (
            Role::User,
            "sess-dddddddd4",
            "/work/project",
            "A question about session files again: how are the turn files named?",
        ),
        (
            Role::Assistant,
            "sess-dddddddd4",
            "/work/project",
            "Each turn file is named by its time, its role and a short hash of its text.",
        ),
    ];
    let harness = Harness::open_at(
        HARNESS,
        &by_crate,
        &by_crate.join(".index").join(xksm::harness::STORE),
    )
    .expect("the scratch store opens");
    for (index, (role, session, cwd, text)) in turns.iter().enumerate() {
        let time = start + index as i64 * 1_500_000;
        run(
            &tool,
            &by_tool,
            &[
                "turn",
                "--harness",
                HARNESS,
                "--session",
                session,
                "--role",
                role.as_str(),
                "--cwd",
                cwd,
                "--time-us",
                &time.to_string(),
            ],
            text,
        );
        harness
            .turn(*role, session, Some(cwd), text, Some(time))
            .expect("the turn is stored");
    }

    // The readable session files: same names, same bytes.
    let tool_files = files(&by_tool.join(HARNESS));
    let crate_files = files(&by_crate.join(HARNESS));
    assert_eq!(
        tool_files.keys().collect::<Vec<_>>(),
        crate_files.keys().collect::<Vec<_>>()
    );
    assert_eq!(tool_files.len(), 17, "13 turn files and 4 session files");
    for (name, bytes) in &tool_files {
        assert_eq!(
            String::from_utf8_lossy(bytes),
            String::from_utf8_lossy(&crate_files[name]),
            "{name}"
        );
    }

    // The recalled context: the crate on its store, the tool on its store, the tool on the
    // crate's store.
    let prompts: [(&str, Option<&str>, Option<&str>); 11] = [
        ("lattice code rotation", Some("sess-bbbbbbbb2"), None),
        (
            "session files of the memory store",
            Some("sess-aaaaaaaa1"),
            None,
        ),
        ("lattice", None, None),
        ("nothing that was ever said", None, None),
        ("rotate_lattice kernel table", Some("sess-dddddddd4"), None),
        (
            "how is the lattice code rotated by the kernel table",
            Some("sess-dddddddd4"),
            Some("/work/project"),
        ),
        (
            "how is the lattice code rotated by the kernel table",
            Some("sess-dddddddd4"),
            Some("/work/other"),
        ),
        (
            "turn files named by time and role",
            Some("sess-aaaaaaaa1"),
            Some("/work/project/sub"),
        ),
        ("lattice.c rotation", Some("sess-cccccccc3"), Some("/")),
        ("second table measured slower", None, Some("/work/other")),
        ("", Some("sess-aaaaaaaa1"), None),
    ];
    let mut answers = Vec::new();
    for (prompt, session, cwd) in prompts {
        let mut args = vec!["context", "--harness", HARNESS];
        if let Some(session) = session {
            args.extend(["--session", session]);
        }
        if let Some(cwd) = cwd {
            args.extend(["--cwd", cwd]);
        }
        let expected = run(&tool, &by_tool, &args, prompt);
        assert_eq!(
            harness.context_in(prompt, session, cwd).unwrap_or_default(),
            expected,
            "{prompt:?} {session:?} {cwd:?}"
        );
        assert_eq!(
            run(&tool, &by_crate, &args, prompt),
            expected,
            "{prompt:?} {session:?} {cwd:?}"
        );
        answers.push(expected);
    }
    let shown = answers.iter().filter(|answer| !answer.is_empty()).count();
    assert!(
        shown >= 6,
        "the comparison is not between empty answers ({shown} shown)"
    );
    let both = &answers[4];
    assert!(
        both.contains("-- Code --\n") && both.contains("| tool_use/code | session sess-aaa |"),
        "the code pool takes part: {both}"
    );

    // The ledger: one line per recall for a session, the same apart from the time (the hashes
    // chain over the recalled blocks, so equal hashes mean equal blocks in the same order).
    let tool_ledger = ledger(&by_tool);
    let crate_ledger = ledger(&by_crate);
    assert_eq!(
        tool_ledger.keys().collect::<Vec<_>>(),
        crate_ledger.keys().collect::<Vec<_>>()
    );
    assert!(tool_ledger.len() >= 3, "{tool_ledger:?}");
    for (name, lines) in &tool_ledger {
        // The tool wrote one more line per prompt (its run on the crate's store went into the
        // crate's ledger): compare the crate's own lines, which come first per call pair.
        let crate_lines: Vec<&str> = crate_ledger[name].lines().collect();
        let tool_lines: Vec<&str> = lines.lines().collect();
        assert_eq!(crate_lines.len(), tool_lines.len() * 2, "{name}");
        for (index, line) in tool_lines.iter().enumerate() {
            let strip = |line: &str| {
                line.split("\"chain_sha256\"")
                    .next()
                    .unwrap_or("")
                    .to_string()
            };
            let call =
                |line: &str, number: usize| line.replacen(&format!("\"call\":{number},"), "", 1);
            assert_eq!(
                strip(&call(crate_lines[index * 2], index * 2 + 1)),
                strip(&call(line, index + 1)),
                "{name} line {index}"
            );
        }
    }

    // The memory tools of the tool's MCP server and of the crate.
    for (query, scope, limit) in [
        ("lattice", "dialogue", 0),
        ("lattice", "all", 3),
        ("kernels", "all-harnesses", 0),
        ("zebra", "dialogue", 0),
    ] {
        let arguments =
            format!("{{\"query\":\"{query}\",\"scope\":\"{scope}\",\"limit\":{limit}}}");
        assert_eq!(
            harness.search(query, limit, Scope::parse(scope)).unwrap(),
            mcp(&tool, &by_tool, "search", &arguments),
            "search {query} {scope}"
        );
        assert_eq!(
            harness.recall(query, limit, Scope::parse(scope)).unwrap(),
            mcp(&tool, &by_tool, "recall", &arguments),
            "recall {query} {scope}"
        );
    }
    assert_eq!(harness.sessions(0), mcp(&tool, &by_tool, "sessions", "{}"));
    assert_eq!(
        harness.sessions(2),
        mcp(&tool, &by_tool, "sessions", "{\"limit\":2}")
    );
    let stats = mcp(&tool, &by_tool, "stats", "{}");
    let tail = |text: &str| text.split_once(':').map(|(_, rest)| rest.to_string());
    assert_eq!(tail(&harness.stats()), tail(&stats), "{stats}");
}

/// A deterministic text of `words` words for turn `index`, from a small vocabulary.
fn generated(index: usize, words: usize) -> String {
    const VOCABULARY: [&str; 48] = [
        "lattice",
        "kernel",
        "table",
        "rotation",
        "vector",
        "scale",
        "code",
        "search",
        "index",
        "session",
        "memory",
        "store",
        "file",
        "turn",
        "harness",
        "prompt",
        "answer",
        "cache",
        "budget",
        "window",
        "token",
        "embedding",
        "matrix",
        "column",
        "row",
        "build",
        "shard",
        "queue",
        "thread",
        "lock",
        "page",
        "slab",
        "header",
        "footer",
        "hash",
        "chain",
        "ledger",
        "recall",
        "gate",
        "pool",
        "score",
        "rank",
        "fusion",
        "noise",
        "signal",
        "project",
        "folder",
        "name",
    ];
    let mut state = (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut out = Vec::new();
    for _ in 0..words {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.push(VOCABULARY[(state % VOCABULARY.len() as u64) as usize]);
    }
    let mut text = out.join(" ");
    text.push('.');
    text
}

#[test]
fn a_store_with_a_word_vector_table_recalls_as_the_tool() {
    let Some(tool) = tool() else {
        return;
    };
    let by_tool = scratch("vectors-tool").join("root");
    let by_crate = scratch("vectors-crate").join("root");
    let harness = Harness::open_at(
        HARNESS,
        &by_crate,
        &by_crate.join(".index").join(xksm::harness::STORE),
    )
    .expect("the scratch store opens");
    let start = 1_796_000_000_000_000_i64;
    // 130 sessions of a prompt and an answer: 260 memories, past the first build (200).
    for index in 0..260 {
        let session = format!("sess-{:08}", index / 2);
        let (role, text) = if index % 2 == 0 {
            (Role::User, generated(index, 9))
        } else {
            (Role::Assistant, generated(index, 24))
        };
        let cwd = if index % 6 < 2 {
            "/work/other"
        } else {
            "/work/project"
        };
        let time = start + index as i64 * 1_000_000;
        run(
            &tool,
            &by_tool,
            &[
                "turn",
                "--harness",
                HARNESS,
                "--session",
                &session,
                "--role",
                role.as_str(),
                "--cwd",
                cwd,
                "--time-us",
                &time.to_string(),
            ],
            &text,
        );
        harness
            .turn(role, &session, Some(cwd), &text, Some(time))
            .expect("the turn is stored");
    }
    let stats = harness.stats();
    assert!(
        !stats.contains("built from 0 memories"),
        "the word-vector table is built: {stats}"
    );
    let tail = |text: &str| text.split_once(':').map(|(_, rest)| rest.to_string());
    assert_eq!(
        tail(&stats),
        tail(&mcp(&tool, &by_tool, "stats", "{}")),
        "the same table"
    );
    let mut shown = 0;
    let prompts: Vec<(String, Option<&str>, Option<&str>)> = vec![
        (generated(10, 9), Some("sess-00000001"), None),
        (
            generated(41, 24),
            Some("sess-00000002"),
            Some("/work/project"),
        ),
        (generated(64, 9), None, Some("/work/other")),
        (
            generated(101, 12),
            Some("sess-00000050"),
            Some("/work/project/sub"),
        ),
        (generated(200, 9) + " " + &generated(202, 9), None, None),
        (
            "lattice kernel rotation table".to_string(),
            Some("sess-00000001"),
            None,
        ),
    ];
    for (prompt, session, cwd) in &prompts {
        let (prompt, session, cwd) = (prompt.as_str(), *session, *cwd);
        let mut args = vec!["context", "--harness", HARNESS];
        if let Some(session) = session {
            args.extend(["--session", session]);
        }
        if let Some(cwd) = cwd {
            args.extend(["--cwd", cwd]);
        }
        let expected = run(&tool, &by_tool, &args, prompt);
        shown += usize::from(!expected.is_empty());
        assert_eq!(
            harness.context_in(prompt, session, cwd).unwrap_or_default(),
            expected,
            "{prompt:?} {session:?} {cwd:?}"
        );
    }
    assert!(shown >= 3, "{shown} prompts recalled something");
    for (query, scope) in [
        ("lattice kernel", "dialogue"),
        ("signal noise", "all-harnesses"),
    ] {
        let arguments = format!("{{\"query\":\"{query}\",\"scope\":\"{scope}\"}}");
        assert_eq!(
            harness.recall(query, 0, Scope::parse(scope)).unwrap(),
            mcp(&tool, &by_tool, "recall", &arguments),
            "recall {query}"
        );
        assert_eq!(
            harness.search(query, 0, Scope::parse(scope)).unwrap(),
            mcp(&tool, &by_tool, "search", &arguments),
            "search {query}"
        );
    }
}
