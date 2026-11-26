//! The harness logic of this crate against the command line tool of XKS-Memory itself: the same
//! turns stored by `xksm turn` in one scratch root and by `Harness::turn` in another must give
//! the same session files and the same recalled context.
//!
//! The tool is found through `XKSM_BIN`, `~/.local/bin/xksm` or `PATH`. Where it is not
//! installed the comparison is skipped with a note, except when `XKSM_CLI_REQUIRED` is set.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use xksm::harness::{Harness, Role};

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
        .env_remove("XKSM_STORE")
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

#[test]
fn the_same_turns_give_the_same_files_and_the_same_recall_as_the_tool() {
    let Some(tool) = tool() else {
        return;
    };
    let by_tool = scratch("tool").join("root");
    let by_crate = scratch("crate").join("root");
    let start = 1_795_000_000_000_000_i64;
    let turns: [(Role, &str, &str); 7] = [
        (
            Role::User,
            "sess-aaaaaaaa1",
            "How is the lattice code of a vector rotated?",
        ),
        (
            Role::Assistant,
            "sess-aaaaaaaa1",
            "The lattice code is rotated by the kernel table.\n\nThe scale is kept beside it.",
        ),
        (Role::ToolUse, "sess-aaaaaaaa1", "Bash\nls lattice/"),
        (Role::ToolResult, "sess-aaaaaaaa1", "kernels.c\nsearch.c"),
        (
            Role::Thinking,
            "sess-aaaaaaaa1",
            "The user wants the rotation of lattice codes.",
        ),
        (
            Role::User,
            "sess-bbbbbbbb2",
            "Where does the memory store keep its session files?",
        ),
        (
            Role::Assistant,
            "sess-bbbbbbbb2",
            "Under the memory root, one folder per session, one file per turn.",
        ),
    ];
    let harness = Harness::open_at(
        HARNESS,
        &by_crate,
        &by_crate.join(".index").join("agents.xksm"),
    )
    .expect("the scratch store opens");
    for (index, (role, session, text)) in turns.iter().enumerate() {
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
                "/work/project",
                "--time-us",
                &time.to_string(),
            ],
            text,
        );
        harness
            .turn(*role, session, Some("/work/project"), text, Some(time))
            .expect("the turn is stored");
    }

    // The readable session files: same names, same bytes.
    let tool_files = files(&by_tool.join(HARNESS));
    let crate_files = files(&by_crate.join(HARNESS));
    assert_eq!(
        tool_files.keys().collect::<Vec<_>>(),
        crate_files.keys().collect::<Vec<_>>()
    );
    assert_eq!(tool_files.len(), 9, "7 turn files and 2 session files");
    for (name, bytes) in &tool_files {
        assert_eq!(
            String::from_utf8_lossy(bytes),
            String::from_utf8_lossy(&crate_files[name]),
            "{name}"
        );
    }

    // The recalled context: the crate on its store, the tool on its store, the tool on the
    // crate's store.
    for (prompt, session) in [
        ("lattice code rotation", Some("sess-bbbbbbbb2")),
        ("session files of the memory store", Some("sess-aaaaaaaa1")),
        ("lattice", None),
        ("nothing that was ever said", None),
    ] {
        let mut args = vec!["context", "--harness", HARNESS];
        if let Some(session) = session {
            args.extend(["--session", session]);
        }
        let expected = run(&tool, &by_tool, &args, prompt);
        assert_eq!(
            harness.context(prompt, session).unwrap_or_default(),
            expected,
            "{prompt:?}"
        );
        assert_eq!(run(&tool, &by_crate, &args, prompt), expected, "{prompt:?}");
    }
    assert!(
        run(
            &tool,
            &by_tool,
            &["context", "--harness", HARNESS],
            "lattice"
        )
        .contains("session sess-aaa"),
        "the comparison is not between two empty answers"
    );
}
