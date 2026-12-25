//! Port of `packages/services/src/zcode-agent/zcodeAgentSpawnCwd.ts` (25 lines): the directory an
//! agent's process is started in when its workspace may be gone.
//!
//! It only chooses a directory. A path that is missing, is a file, stands below a file or may not
//! be read counts as gone, whatever the error; without a directory to fall back on the wanted path
//! stays, and the start itself reports what is wrong.
//!
//! Difference: the original's second argument, the probe of a path, is a parameter of the inner
//! function only; every caller of the original but its test leaves it out.
//!
//! Proven by the 75 `spawn-cwd` and 9 `spawn-probe` rows of lanes/t26/group_e_probe.out, the 2
//! cases of the original's own test among them (node 26.15.0; 24.14.0, which the original pins, is
//! not measured).

use std::io;

/// Where an agent is wanted and what stands ready instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZCodeAgentSpawnCwdOptions<'a> {
    /// The wanted directory.
    pub requested_cwd: &'a str,
    /// The workspace; only a start in the workspace itself may fall back.
    pub workspace_path: &'a str,
    /// The directory to fall back on.
    pub spawn_fallback_cwd: Option<&'a str>,
}

/// Where an agent is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentSpawnCwd {
    /// The directory.
    pub cwd: String,
    /// Whether it is the one to fall back on.
    pub used_fallback: bool,
    /// Whether it is there.
    pub cwd_exists: bool,
}

/// The directory for a start with `options`.
pub fn resolve_zcode_agent_spawn_cwd(options: ZCodeAgentSpawnCwdOptions) -> ZCodeAgentSpawnCwd {
    resolve_with(options, &|path| {
        std::fs::metadata(path).map(|found| found.is_dir())
    })
}

/// `is_directory` answers whether a path is a directory, or why that cannot be told.
fn resolve_with(
    options: ZCodeAgentSpawnCwdOptions,
    is_directory: &dyn Fn(&str) -> io::Result<bool>,
) -> ZCodeAgentSpawnCwd {
    let usable = |path: &str| !path.is_empty() && is_directory(path).unwrap_or(false);
    let cwd_exists = usable(options.requested_cwd);
    if options.requested_cwd == options.workspace_path
        && !cwd_exists
        && let Some(fallback) = options.spawn_fallback_cwd.filter(|path| usable(path))
    {
        return ZCodeAgentSpawnCwd {
            cwd: fallback.to_owned(),
            used_fallback: true,
            cwd_exists: true,
        };
    }
    ZCodeAgentSpawnCwd {
        cwd: options.requested_cwd.to_owned(),
        used_fallback: false,
        cwd_exists,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::{Value, json};

    use super::*;

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t26/group_e_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn shown(answer: &ZCodeAgentSpawnCwd, root: &str) -> Value {
        json!({
            "cwd": answer.cwd.replace(root, "SCRATCH"),
            "usedFallback": answer.used_fallback,
            "cwdExists": answer.cwd_exists,
        })
    }

    #[test]
    fn a_directory_is_chosen_as_the_rows_say() {
        let scratch = std::env::current_exe()
            .expect("the test executable")
            .parent()
            .expect("its directory")
            .join(format!("t26-spawn-cwd-{}", std::process::id()));
        for directory in ["dir", "other"] {
            std::fs::create_dir_all(scratch.join(directory)).expect("a scratch directory");
        }
        std::fs::write(scratch.join("file"), "x").expect("a file");
        let root = scratch.to_str().expect("a path of text");

        let rows = rows("spawn-cwd");
        assert_eq!(rows.len(), 75);
        for row in &rows {
            let real = |key: &str| row[key].as_str().map(|path| path.replace("SCRATCH", root));
            let requested = real("requestedCwd").expect("a path");
            let workspace = real("workspacePath").expect("a workspace");
            let fallback = real("spawnFallbackCwd");
            let answer = resolve_zcode_agent_spawn_cwd(ZCodeAgentSpawnCwdOptions {
                requested_cwd: &requested,
                workspace_path: &workspace,
                spawn_fallback_cwd: fallback.as_deref(),
            });
            assert_eq!(row["answer"], shown(&answer, root), "{row}");
        }
        std::fs::remove_dir_all(&scratch).expect("the scratch directory goes");
    }

    #[test]
    fn the_paths_are_asked_as_the_rows_say() {
        let rows = rows("spawn-probe");
        assert_eq!(rows.len(), 9);
        for row in &rows {
            let asked = RefCell::new(Vec::new());
            let probe = |path: &str| {
                asked.borrow_mut().push(path.to_owned());
                let key = if path == "/old" {
                    "requested"
                } else {
                    "fallback"
                };
                match row[key].as_str().expect("an answer") {
                    "denied" => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
                    answer => Ok(answer == "directory"),
                }
            };
            let options = ZCodeAgentSpawnCwdOptions {
                requested_cwd: "/old",
                workspace_path: "/old",
                spawn_fallback_cwd: Some("/fallback"),
            };
            let answer = resolve_with(options, &probe);
            assert_eq!(row["answer"], shown(&answer, "SCRATCH"), "{row}");
            assert_eq!(row["asked"], json!(*asked.borrow()), "{row}");
        }
    }
}
