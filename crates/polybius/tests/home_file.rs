//! The instruction file of the home directory: which file is taken, in a scratch directory
//! under the build's own temporary directory.

use std::fs;
use std::path::PathBuf;

use polybius::chat_home::{HomeFile, MAX_BYTES, candidates, load};

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("home-file-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn names(dir: &std::path::Path) -> Vec<String> {
    candidates(dir)
        .iter()
        .map(|path| path.file_name().unwrap().to_str().unwrap().to_string())
        .collect()
}

#[test]
fn claude_md_wins_over_agents_md_and_spelling_does_not_matter() {
    let dir = scratch("order");
    assert_eq!(load(&dir), Ok(None));
    assert!(candidates(&dir.join("missing")).is_empty());

    fs::write(dir.join("notes.md"), "not this").unwrap();
    fs::write(dir.join("Agents.md"), "\n  from agents  \n").unwrap();
    assert_eq!(
        load(&dir),
        Ok(Some(HomeFile {
            label: "~/Agents.md".to_string(),
            path: dir.join("Agents.md"),
            text: "from agents".to_string(),
        }))
    );

    fs::write(dir.join("claude.md"), "from lower-case claude").unwrap();
    assert_eq!(names(&dir), ["claude.md", "Agents.md"]);
    assert_eq!(load(&dir).unwrap().unwrap().label, "~/claude.md");

    // The exact spelling comes before another spelling of the same name.
    fs::write(dir.join("CLAUDE.md"), "from CLAUDE").unwrap();
    fs::write(dir.join("AGENTS.md"), "from AGENTS").unwrap();
    assert_eq!(
        names(&dir),
        ["CLAUDE.md", "claude.md", "AGENTS.md", "Agents.md"]
    );
    let file = load(&dir).unwrap().unwrap();
    assert_eq!(
        (file.label.as_str(), file.text.as_str()),
        ("~/CLAUDE.md", "from CLAUDE")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn empty_files_and_directories_are_passed_over() {
    let dir = scratch("empty");
    fs::write(dir.join("CLAUDE.md"), "  \n\n").unwrap();
    assert_eq!(load(&dir), Ok(None));
    fs::write(dir.join("AGENTS.md"), "use the fallback").unwrap();
    assert_eq!(load(&dir).unwrap().unwrap().label, "~/AGENTS.md");

    let other = scratch("directory");
    fs::create_dir(other.join("CLAUDE.md")).unwrap();
    assert!(candidates(&other).is_empty());
    assert_eq!(load(&other), Ok(None));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&other);
}

#[test]
fn a_link_to_a_file_counts_and_an_oversized_file_is_refused() {
    let dir = scratch("link");
    fs::write(dir.join("real.md"), "linked text").unwrap();
    std::os::unix::fs::symlink(dir.join("real.md"), dir.join("AGENTS.md")).unwrap();
    assert_eq!(load(&dir).unwrap().unwrap().text, "linked text");

    let big = scratch("big");
    fs::write(dir.join("CLAUDE.md"), "x").unwrap();
    fs::write(big.join("CLAUDE.md"), vec![b'a'; MAX_BYTES as usize + 1]).unwrap();
    let error = load(&big).unwrap_err();
    assert!(
        error.starts_with("~/CLAUDE.md is 1048577 bytes: too large for a system prompt"),
        "{error}"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&big);
}
