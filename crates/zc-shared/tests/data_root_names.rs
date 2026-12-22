//! The names of this program's data are written once (ruling R-ROOT-1). This test reads every
//! Rust source file of the workspace and fails on a line that breaks one of four rules:
//!
//! 1. No line outside a comment names the original's data root directory. The one definition
//!    is `zc_shared::data_root`; a path that really means the original's own directory is
//!    built from `ORIGINAL_DATA_ROOT_DIR_NAME` or `original_data_root_dir_name!()`, and a row
//!    recorded from the original is pasted with this program's name or loaded through
//!    `zc_shared::data_root::port_names`.
//! 2. Production code does not spell this program's data root name as a literal: it uses
//!    `ZCODE_DATA_ROOT_DIR_NAME` or `data_root_dir_name!()`.
//! 3. Production code captures the process environment only through `zc_shared::port_env`
//!    (`process_env`, `process_var`), which enters `POLYBIUS_X` under the original's names. A
//!    capture that keeps only `PATH` is allowed.
//! 4. Every `POLYBIUS_` variable that production code names is listed in
//!    `zc_shared::port_env::OWN_VARIABLES`, so it is never taken for a name of the original.
//!
//! Production code is a file under a crate's `src` directory up to its first `#[cfg(test)]`
//! line. A directory name is an occurrence that is not part of a longer identifier or a field
//! access (`env.zcodium_x` and `dev.zcodium.app` are not directory names).

use std::fs;
use std::path::{Path, PathBuf};

use zc_shared::data_root::{ORIGINAL_DATA_ROOT_DIR_NAME, ZCODE_DATA_ROOT_DIR_NAME};
use zc_shared::port_env::{OWN_VARIABLES, PORT_PREFIX};

/// The files that define the names (relative to `crates/`).
const DEFINITIONS: [&str; 3] = [
    "zc-shared/src/data_root.rs",
    "zc-shared/src/port_env.rs",
    "zc-shared/src/project_names.rs",
];

/// Whether `line` spells a project-level name of either program (rule 5): the directory names
/// `.polybius` / `.zcode` or the file names `polybius.json` / `zcode.json`, as a path part.
///
/// Not a project-level name (other names of the original, not this rule's): `.zcode-plugin`,
/// `.zcode-migration-backups` (followed by `-`), `com.zcode/...`, `application/vnd.zcode...`,
/// `window.zcode`, `help.zcodeEndpoint` (preceded or followed by a word character), and the
/// home-level directory written as `~/.zcode` or `/home/<user>/.zcode` (the official client's
/// data root, ruling R-ROOT-2).
fn names_project_level(line: &str) -> bool {
    let bytes = line.as_bytes();
    let names = [
        zc_shared::project_names::PROJECT_DIR_NAME,
        zc_shared::project_names::ORIGINAL_PROJECT_DIR_NAME,
        zc_shared::project_names::PROJECT_CONFIG_FILE_NAME,
        zc_shared::project_names::ORIGINAL_PROJECT_CONFIG_FILE_NAME,
    ];
    for name in names {
        let mut from = 0;
        while let Some(at) = line[from..].find(name).map(|at| at + from) {
            from = at + name.len();
            let before = at.checked_sub(1).map(|index| bytes[index]);
            let after = bytes.get(at + name.len()).copied();
            if before.is_some_and(|byte| is_word(byte) || byte == b'.' || byte == b'-')
                || after.is_some_and(|byte| is_word(byte) || byte == b'-')
            {
                continue;
            }
            let head = &line[..at];
            let home_level = head.ends_with("~/")
                || head
                    .rfind("/home/")
                    .is_some_and(|start| head[start + 6..].matches('/').count() == 1)
                    && head.ends_with('/');
            if !home_level {
                return true;
            }
        }
    }
    false
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
        .map(|entry| entry.expect("a directory entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Whether `line` holds `name` as a directory name (see the file comment).
fn names_directory(line: &str, name: &str) -> bool {
    let bytes = line.as_bytes();
    let mut from = 0;
    while let Some(at) = line[from..].find(name).map(|at| at + from) {
        let before = at.checked_sub(1).map(|index| bytes[index]);
        let after = bytes.get(at + name.len()).copied();
        let part_of_more = before.is_some_and(|byte| is_word(byte) || byte == b')' || byte == b']')
            || after.is_some_and(is_word);
        if !part_of_more {
            return true;
        }
        from = at + name.len();
    }
    false
}

/// The `POLYBIUS_` variable names a line spells inside string literals, without the prefix.
fn port_variables(line: &str) -> Vec<&str> {
    let quoted = format!("\"{PORT_PREFIX}");
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find(&quoted) {
        let tail = &rest[at + quoted.len()..];
        let end = tail
            .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
            .unwrap_or(tail.len());
        if tail[end..].starts_with('"') && end > 0 {
            out.push(&tail[..end]);
        }
        rest = &tail[end..];
    }
    out
}

#[test]
fn the_names_of_this_programs_data_are_written_once() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    let mut files = Vec::new();
    rust_files(crates, &mut files);
    assert!(
        files.len() > 1000,
        "the workspace's sources: {}",
        files.len()
    );
    let this_file = Path::new("zc-shared/tests/data_root_names.rs");
    let mut broken = Vec::new();
    for path in &files {
        let relative = path.strip_prefix(crates).expect("under crates");
        if relative == this_file || DEFINITIONS.iter().any(|file| relative == Path::new(file)) {
            continue;
        }
        let in_src = relative
            .components()
            .nth(1)
            .is_some_and(|part| part.as_os_str() == "src");
        let text =
            fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let mut production = in_src;
        for (index, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("#[cfg(test)]") {
                production = false;
            }
            if trimmed.starts_with("//") {
                continue;
            }
            let mut report = |rule: &str| {
                broken.push(format!("{}:{}: {rule}", relative.display(), index + 1));
            };
            if names_directory(line, ORIGINAL_DATA_ROOT_DIR_NAME) {
                report("rule 1: the original's data root directory is named");
            }
            if !production {
                continue;
            }
            if names_directory(line, ZCODE_DATA_ROOT_DIR_NAME) {
                report("rule 2: this program's data root name is spelled as a literal");
            } else if names_project_level(line) {
                report("rule 5: a project-level name is spelled outside zc_shared::project_names");
            }
            let captures = line.contains("env::vars()") || line.contains("env::vars_os()");
            let reads_original = ["env::var(\"ZCO", "env::var_os(\"ZCO"]
                .iter()
                .any(|read| line.contains(read));
            if (captures && !line.contains("\"PATH\"")) || reads_original {
                report("rule 3: the process environment is captured outside zc_shared::port_env");
            }
            for name in port_variables(line) {
                if OWN_VARIABLES.binary_search(&name).is_err() {
                    report("rule 4: a POLYBIUS_ variable that is not in OWN_VARIABLES");
                }
            }
        }
    }
    assert!(
        broken.is_empty(),
        "{} lines break ruling R-ROOT-1 (see the comment at the top of {}):\n{}",
        broken.len(),
        this_file.display(),
        broken.join("\n")
    );
}

#[test]
fn the_line_rules_tell_a_directory_name_from_an_identifier() {
    let original = ORIGINAL_DATA_ROOT_DIR_NAME;
    assert!(names_directory(
        &format!("home.join(\"{original}\")"),
        original
    ));
    assert!(names_directory(&format!("\"~/{original}/cli\""), original));
    assert!(names_directory(
        &format!("\"{original}-root.json\""),
        original
    ));
    assert!(!names_directory(
        &format!("env{original}_deps_base_url"),
        original
    ));
    assert!(!names_directory(
        &format!("\"dev{original}.app\""),
        original
    ));
    assert!(!names_directory(
        &format!("window{original}DataRootDecision"),
        original
    ));
    for spelled in [
        "dir.join(\".zcode\")",
        "\".zcode/workflows\"",
        "join_path(&[directory, \"zcode.json\"])",
        "\"polybius.json\"",
        "\"see .zcode/agents/*.md\"",
    ] {
        assert!(names_project_level(spelled), "{spelled}");
    }
    for other in [
        "\".zcode-plugin\"",
        "\".zcode-migration-backups\"",
        "\"com.zcode/official-mcp-auth\"",
        "\"application/vnd.zcode.x+json\"",
        "window.zcode",
        "\"titleBar.menu.help.zcodeEndpoint\"",
        "\"not the user default ~/.zcode/AGENTS.md\"",
        "\"/home/dev/.zcode/server\"",
        "zc_shared::project_names::PROJECT_DIR_NAME",
    ] {
        assert!(!names_project_level(other), "{other}");
    }
    assert_eq!(
        port_variables(
            "let a = var(\"POLYBIUS_MODEL\"); let b = \"POLYBIUS_\"; let c = \"POLYBIUS_X1\";"
        ),
        ["MODEL", "X1"]
    );
}
