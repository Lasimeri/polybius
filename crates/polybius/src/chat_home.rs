//! `chat_home`: the user's instructions, taken from an instruction file in the home directory.
//!
//! When no custom system prompt is given, the chat screen looks in the user's home directory
//! for a file named `CLAUDE.md` or `AGENTS.md`, in that order, and sends its text as ZCodium
//! sends instruction files: as the user's default instructions in the `# agentsMd` context of
//! the request (`chat_session::home_instructions`), beside ZCodium's own system prompt. Names
//! are compared without regard to case, so `Agents.md` counts; an exact spelling wins over
//! another one, and an empty file counts as absent.
//!
//! The file is read once at start and again only on `/system reload`. Instructions that
//! changed between two turns would change the start of every request, and the server would
//! have to process the whole conversation again.

use std::fs;
use std::path::{Path, PathBuf};

/// The file names looked for, in order of preference.
pub const HOME_FILES: [&str; 2] = ["CLAUDE.md", "AGENTS.md"];
/// A larger file is not taken as instructions.
pub const MAX_BYTES: u64 = 1024 * 1024;

/// An instruction file that was found and read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeFile {
    /// How the screen names it, for example `~/CLAUDE.md`.
    pub label: String,
    /// Where it is.
    pub path: PathBuf,
    /// Its text, without leading and trailing white space.
    pub text: String,
}

/// The home directory of the user (`HOME`).
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// The instruction files of `dir`, best first: `CLAUDE.md` before `AGENTS.md`, the exact
/// spelling before other spellings, then by name. Directories with such a name are skipped;
/// a symbolic link to a file counts.
pub fn candidates(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(usize, bool, String)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(rank) = HOME_FILES
            .iter()
            .position(|wanted| wanted.eq_ignore_ascii_case(name))
        else {
            continue;
        };
        if fs::metadata(entry.path()).is_ok_and(|meta| meta.is_file()) {
            found.push((rank, name != HOME_FILES[rank], name.to_string()));
        }
    }
    found.sort();
    found
        .into_iter()
        .map(|(_, _, name)| dir.join(name))
        .collect()
}

/// Reads the instruction file of `dir`: the best candidate that has text. `Ok(None)` when
/// there is none; `Err` with a reason when the best one cannot be used.
pub fn load(dir: &Path) -> Result<Option<HomeFile>, String> {
    for path in candidates(dir) {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_string();
        let size = fs::metadata(&path)
            .map_err(|err| format!("cannot read ~/{name}: {err}"))?
            .len();
        if size > MAX_BYTES {
            return Err(format!(
                "~/{name} is {size} bytes: too large for instructions (the limit is {MAX_BYTES})"
            ));
        }
        let bytes = fs::read(&path).map_err(|err| format!("cannot read ~/{name}: {err}"))?;
        let text = String::from_utf8_lossy(&bytes).trim().to_string();
        if !text.is_empty() {
            return Ok(Some(HomeFile {
                label: format!("~/{name}"),
                path,
                text,
            }));
        }
    }
    Ok(None)
}
