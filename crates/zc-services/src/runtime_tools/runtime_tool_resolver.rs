//! Port of `packages/services/src/runtime-tools/runtimeToolResolver.ts` (167 lines), ported but for
//! its win32 branches: where the bundled search tools stand, and the variables that hand them to
//! a child process.
//!
//! NOT PORTED: the win32 branches, the original's lines 37 to 41 (`PATHEXT`), the `.exe` of line
//! 141 and a `;` between the entries of PATH. They wait on a win32 path module, which the libraries
//! of the port lack.
//!
//! RECORDED DEVIATION: `accessSync(path, X_OK)` is here "the path exists and an execute bit is
//! set", as in crates/zc-adapters. The two differ where the only execute bits are those of
//! somebody else: such a file counts here and not in the original.
//!
//! Differences:
//! - What the original asks its process for comes in [`RuntimeToolHost`]. This program has no
//!   module directory and no resources path of its own; the places that rest on them are looked at
//!   when a host names them.
//! - The environment is an argument; the original takes its process's when none is handed in.
//! - A binary that is not found is `None`, where the original answers null.
//!
//! Proven by the 20 `path-entries` and 28 `tool-case` rows of lanes/t26/group_f_probe.out, the 5
//! cases of the original's own test among them (node 26.15.0; 24.14.0, which the original pins, is
//! not measured). READ, NOT PROBED: the two places below the original's module directory (its lines
//! 65 to 68), for a row would write into the reference tree.

use std::collections::BTreeMap;

use zc_json::number::is_js_whitespace;
use zc_libs::{node_os, posix_path};
use zc_shared::runtime_tool_runtime::{RuntimeToolId, get_runtime_tool_runtime};

/// What stands between two entries of PATH.
const PATH_DELIMITER: &str = ":";

/// What a host knows of its own places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeToolHost {
    /// The working directory.
    pub cwd: String,
    /// The directory of a packaged program's resources.
    pub resources_path: Option<String>,
    /// The directory of the original's module.
    pub module_dir: Option<String>,
}

impl RuntimeToolHost {
    /// This process: its working directory and nothing else.
    pub fn of_process() -> RuntimeToolHost {
        RuntimeToolHost {
            cwd: std::env::current_dir()
                .map(|cwd| cwd.to_string_lossy().into_owned())
                .unwrap_or_default(),
            resources_path: None,
            module_dir: None,
        }
    }

    /// `parts` below `start`, absolute.
    fn place(&self, start: &str, parts: &[&str]) -> String {
        let mut path = vec![start];
        path.extend(parts);
        posix_path::resolve(&self.cwd, &path)
    }

    /// Whether a path is there and has an execute bit; a directory counts too.
    fn is_executable_file(&self, path: &str) -> bool {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(self.place(path, &[]))
            .is_ok_and(|found| found.permissions().mode() & 0o111 != 0)
    }

    /// Where a directory of bundled tools for this platform can stand, in the order of the search.
    fn bundled_tool_roots(&self) -> Vec<String> {
        let key = format!("{}-{}", node_os::platform(), node_os::arch());
        let key = key.as_str();
        let mut roots = vec![
            self.place("bundled-tools", &[key]),
            self.place("packages", &["desktop", "bundled-tools", key]),
            self.place("..", &["desktop", "bundled-tools", key]),
        ];
        if let Some(module_dir) = self.module_dir.as_deref().filter(|dir| !dir.is_empty()) {
            let beside = ["..", "..", "..", "desktop", "bundled-tools", key];
            roots.push(self.place(module_dir, &beside));
            roots.push(self.place(module_dir, &beside[1..]));
        }
        roots
    }
}

fn resolve_command_on_path(
    command: &str,
    env: &BTreeMap<String, String>,
    host: &RuntimeToolHost,
) -> Option<String> {
    env.get("PATH")?
        .split(PATH_DELIMITER)
        .filter(|entry| !entry.is_empty())
        .map(|entry| posix_path::join(&[entry, command]))
        .find(|candidate| host.is_executable_file(candidate))
}

fn join_unique_path_entries<'a>(entries: impl Iterator<Item = &'a str>) -> String {
    let mut unique: Vec<&str> = Vec::new();
    for entry in entries {
        if !entry.is_empty() && !unique.contains(&entry) {
            unique.push(entry);
        }
    }
    unique.join(PATH_DELIMITER)
}

/// `entries` before those of `current_path`, each once and none empty.
pub fn prepend_path_entries(current_path: Option<&str>, entries: &[String]) -> String {
    let current = current_path.unwrap_or_default().split(PATH_DELIMITER);
    join_unique_path_entries(entries.iter().map(String::as_str).chain(current))
}

/// `entries` behind those of `current_path`, each once and none empty.
pub fn append_path_entries(current_path: Option<&str>, entries: &[String]) -> String {
    let current = current_path.unwrap_or_default().split(PATH_DELIMITER);
    join_unique_path_entries(current.chain(entries.iter().map(String::as_str)))
}

/// The program of a tool: the one its variable names, else a bundled one, else one on PATH.
pub fn find_runtime_tool_binary(
    tool_id: RuntimeToolId,
    env: &BTreeMap<String, String>,
    host: &RuntimeToolHost,
) -> Option<String> {
    let runtime = get_runtime_tool_runtime(tool_id);
    let segments = (runtime.resolve_entry_segments)(node_os::platform());
    let trimmed = |name: &str| {
        env.get(name)
            .map(|value| value.trim_matches(is_js_whitespace))
            .filter(|value| !value.is_empty())
    };
    if let Some(named) = trimmed(runtime.binary_env_var)
        && host.is_executable_file(named)
    {
        return Some(named.to_owned());
    }

    let mut below_root = vec![runtime.bundled_resource_dir];
    below_root.extend(segments.iter().map(String::as_str));
    let resources_path = host.resources_path.as_deref();
    let mut roots: Vec<String> = [
        trimmed("ZCODE_SERVER_RUNTIME_ROOT"),
        resources_path.filter(|path| !path.is_empty()),
    ]
    .into_iter()
    .flatten()
    .map(|root| host.place(root, &["tools"]))
    .collect();
    roots.extend(host.bundled_tool_roots());
    roots
        .iter()
        .map(|root| host.place(root, &below_root))
        .find(|candidate| host.is_executable_file(candidate))
        .or_else(|| resolve_command_on_path(segments.last()?, env, host))
}

/// The variables that hand the tools to a child process: one for each tool that is found, and a
/// PATH with their directories at its end, so that the user's own come first.
pub fn build_runtime_tool_env_patch(
    tool_ids: &[RuntimeToolId],
    base_env: &BTreeMap<String, String>,
    host: &RuntimeToolHost,
) -> Vec<(String, String)> {
    let mut patch: Vec<(String, String)> = Vec::new();
    let mut directories: Vec<String> = Vec::new();
    for &tool_id in tool_ids {
        let Some(binary) = find_runtime_tool_binary(tool_id, base_env, host) else {
            continue;
        };
        directories.push(posix_path::dirname(&binary));
        let name = get_runtime_tool_runtime(tool_id).binary_env_var;
        if !patch.iter().any(|(standing, _)| standing == name) {
            patch.push((name.to_owned(), binary));
        }
    }
    if !directories.is_empty() {
        let current = base_env.get("PATH").map(String::as_str);
        let path = append_path_entries(current, &directories);
        patch.push(("PATH".to_owned(), path));
    }
    patch
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use serde_json::{Value, json};

    use super::*;

    const TOOLS: [RuntimeToolId; 3] = [
        RuntimeToolId::Bfs,
        RuntimeToolId::Ripgrep,
        RuntimeToolId::Ugrep,
    ];

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t26/group_f_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    #[test]
    fn path_entries_are_joined_as_the_rows_say() {
        let rows = rows("path-entries");
        assert_eq!(rows.len(), 20);
        for row in &rows {
            let entries: Vec<String> =
                serde_json::from_value(row["entries"].clone()).expect("the entries of a row");
            let join = match row["name"].as_str().expect("a name") {
                "prepend" => prepend_path_entries,
                "append" => append_path_entries,
                other => panic!("no function for {other}"),
            };
            assert_eq!(
                row["answer"],
                join(row["current"].as_str(), &entries),
                "{row}"
            );
        }
    }

    #[test]
    fn a_tool_is_found_and_handed_on_as_the_rows_say() {
        let scratch = std::env::current_exe()
            .expect("the test executable")
            .parent()
            .expect("its directory")
            .join(format!("t26-runtime-tools-{}", std::process::id()));
        let key = format!("{}-{}", node_os::platform(), node_os::arch());
        let rows = rows("tool-case");
        assert_eq!(rows.len(), 28);
        for (index, row) in rows.iter().enumerate() {
            let root = scratch.join(index.to_string());
            let root = root.to_str().expect("a path of text");
            let real = |text: &str| text.replace("ROOT", root).replace("KEY", &key);
            let shown = |text: &str| text.replace(root, "ROOT").replace(&key, "KEY");
            std::fs::create_dir_all(format!("{root}/work")).expect("a working directory");
            for file in row["files"].as_array().expect("files") {
                let path = format!("{root}/{}", real(file[0].as_str().expect("a path")));
                let parent = std::path::Path::new(&path).parent().expect("a parent");
                std::fs::create_dir_all(parent).expect("a directory");
                std::fs::write(&path, "x").expect("a file");
                let mode = u32::try_from(file[1].as_u64().expect("a mode")).expect("a small mode");
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
                    .expect("its mode");
            }
            let env: BTreeMap<String, String> = row["env"]
                .as_object()
                .expect("an environment")
                .iter()
                .map(|(name, value)| (name.clone(), real(value.as_str().expect("a value"))))
                .collect();
            let host = RuntimeToolHost {
                cwd: format!("{root}/work"),
                resources_path: row["resources"].as_str().map(real),
                module_dir: None,
            };

            let found: Vec<Value> = TOOLS
                .iter()
                .map(|&tool| {
                    let path = find_runtime_tool_binary(tool, &env, &host);
                    json!([tool, path.as_deref().map(shown)])
                })
                .collect();
            assert_eq!(row["found"], json!(found), "{row}");

            let patch = |tools: &[RuntimeToolId]| -> Value {
                build_runtime_tool_env_patch(tools, &env, &host)
                    .iter()
                    .map(|(name, value)| json!([name, shown(value)]))
                    .collect()
            };
            assert_eq!(row["patch"], patch(&TOOLS), "{row}");
            let reversed: Vec<RuntimeToolId> = TOOLS.iter().rev().copied().collect();
            assert_eq!(row["reversed"], patch(&reversed), "{row}");
            assert_eq!(row["none"], patch(&[]), "{row}");
        }
        std::fs::remove_dir_all(&scratch).expect("the scratch directory goes");
    }
}
