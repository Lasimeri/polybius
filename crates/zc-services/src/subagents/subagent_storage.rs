//! Port of `packages/services/src/subagents/subagentStorage.ts` (65 lines): where the subagents of
//! the user and of a workspace are kept.
//!
//! Differences:
//! - The user's data lies below THIS program's data root name, and so does the config file that can
//!   name another place (`storage.dir`). No data root of the original is looked for.
//! - [`resolve_workspace_subagent_root`] answers the place to WRITE, below this program's project
//!   directory name. WHO LISTS A WORKSPACE'S SUBAGENTS takes
//!   `zc_shared::project_names::listed_directories(project, &["agents"])`, which reads the
//!   original's name too; this function alone would not find them.
//! - The environment, the user's directory of the operating system, the working directory and the
//!   reader of the config file are handed in: nothing here reads the process.
//!
//! As in the original, a config file that cannot be read or is no JSON counts as one that names no
//! place, and no error is made of it.
//!
//! No Debug: [`SubagentStorageOptions`] (an environment).
//!
//! Proven by the 48 `storage`, `workspace` and `path` rows of lanes/t26/group_m_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured). Read, not probed: the operating
//! system's directory as the last choice, because a row would name a real one.

use std::collections::BTreeMap;
use std::io;

use zc_json::js_parse::js_json_parse;
use zc_json::number::is_js_whitespace;
use zc_libs::posix_path::{is_absolute, join, resolve};
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::project_names::PROJECT_DIR_NAME;

const DEFAULT_STORAGE_DIR: &str = concat!("~/", zc_shared::data_root_dir_name!());

/// Where the user's directory comes from, and what the paths are resolved against.
pub struct SubagentStorageOptions<'a> {
    /// The user's directory; one of blanks alone counts as none.
    pub home_dir: Option<&'a str>,
    /// The environment: `HOME`, then `USERPROFILE`, when no directory is given.
    pub env: &'a BTreeMap<String, String>,
    /// The user's directory by the operating system, the last choice.
    pub os_home_dir: &'a str,
    /// The working directory.
    pub cwd: &'a str,
    /// Reads the user's config file as text.
    pub read_config_file: &'a dyn Fn(&str) -> io::Result<String>,
}

/// The text without JavaScript's white space at its ends; `None` when nothing is left.
fn trimmed(text: &str) -> Option<&str> {
    Some(text.trim_matches(is_js_whitespace)).filter(|text| !text.is_empty())
}

/// The user's directory. One that is handed in is taken as it stands, blanks included.
pub fn resolve_user_home_dir(options: &SubagentStorageOptions<'_>) -> String {
    let from_env = |name| options.env.get(name).and_then(|value| trimmed(value));
    options
        .home_dir
        .filter(|home| trimmed(home).is_some())
        .or_else(|| from_env("HOME"))
        .or_else(|| from_env("USERPROFILE"))
        .unwrap_or(options.os_home_dir)
        .to_owned()
}

/// Where the user's subagents are kept.
pub fn resolve_user_subagent_root(options: &SubagentStorageOptions<'_>) -> String {
    join(&[&resolve_zcode_storage_root(options), "agents"])
}

/// Where a workspace's subagents are written (see the header for a listing).
pub fn resolve_workspace_subagent_root(workspace_path: &str) -> String {
    join(&[workspace_path, PROJECT_DIR_NAME, "agents"])
}

/// The file that keeps the state of the subagents.
pub fn resolve_subagent_state_file(options: &SubagentStorageOptions<'_>) -> String {
    let root = resolve_zcode_storage_root(options);
    join(&[&root, "v2", "agents-state.json"])
}

/// The user's data root: `storage.dir` of the config file, else the default.
pub fn resolve_zcode_storage_root(options: &SubagentStorageOptions<'_>) -> String {
    let home = resolve_user_home_dir(options);
    let config_file = join(&[&home, ZCODE_DATA_ROOT_DIR_NAME, "cli", "config.json"]);
    let config = (options.read_config_file)(&config_file)
        .ok()
        .and_then(|raw| js_json_parse(&raw).ok());
    let storage_dir = config
        .as_ref()
        .and_then(|config| config.get("storage")?.get("dir")?.as_str())
        .and_then(trimmed);
    resolve_config_path(storage_dir.unwrap_or(DEFAULT_STORAGE_DIR), options)
}

/// A path of the config file: `~/` is the user's directory, a relative path starts at the working
/// directory.
pub fn resolve_config_path(path: &str, options: &SubagentStorageOptions<'_>) -> String {
    let expanded = match path.strip_prefix("~/") {
        Some(rest) => join(&[&resolve_user_home_dir(options), rest]),
        None => path.to_owned(),
    };
    if is_absolute(&expanded) {
        expanded
    } else {
        resolve(options.cwd, &[&expanded])
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::{Value, json};
    use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
    use zc_shared::project_names::{ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_m_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    /// A value of the record with this program's name of the data root.
    fn own(value: &Value) -> Value {
        let text = value
            .to_string()
            .replace("@ROOT@", ZCODE_DATA_ROOT_DIR_NAME);
        serde_json::from_str(&text).expect("the names need no escape")
    }

    #[test]
    fn the_users_places_are_the_originals_below_the_own_root() {
        for row in rows("storage", 36) {
            let read = RefCell::new(Vec::new());
            let env = serde_json::from_value(row["env"].clone()).expect("an environment");
            let options = SubagentStorageOptions {
                home_dir: row["homeDir"].as_str(),
                env: &env,
                os_home_dir: "/invented/system",
                cwd: "/invented/cwd",
                read_config_file: &|path| {
                    read.borrow_mut().push(json!([path, "utf8"]));
                    let text = row["text"].as_str();
                    text.map(str::to_owned)
                        .ok_or_else(|| io::Error::other("refused"))
                },
            };
            let got = json!({
                "user": resolve_user_home_dir(&options),
                "root": resolve_zcode_storage_root(&options),
                "agents": resolve_user_subagent_root(&options),
                "state": resolve_subagent_state_file(&options),
            });
            assert!(got == own(&row["answer"]), "{}", row["name"]);
            assert!(
                json!(*read.borrow()) == own(&row["read"]),
                "{}",
                row["name"]
            );
        }
    }

    #[test]
    fn a_workspaces_place_and_a_path_of_the_config() {
        for row in rows("workspace", 5) {
            let path = row["path"].as_str().expect("a path");
            // The row of the empty path holds the original's name itself.
            let expected = row["answer"].as_str().expect("a path");
            let expected = expected
                .replace("@PROJECT@", PROJECT_DIR_NAME)
                .replace(ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME);
            assert_eq!(resolve_workspace_subagent_root(path), expected, "{path:?}");
        }
        let env = BTreeMap::new();
        let options = SubagentStorageOptions {
            home_dir: Some("/invented/given"),
            env: &env,
            os_home_dir: "/invented/system",
            cwd: "/invented/cwd",
            read_config_file: &|_| Err(io::Error::other("nothing is read here")),
        };
        for row in rows("path", 7) {
            let path = row["path"].as_str().expect("a path");
            assert_eq!(
                resolve_config_path(path, &options),
                row["answer"],
                "{path:?}"
            );
        }
    }
}
