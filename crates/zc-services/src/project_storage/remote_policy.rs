//! Port of `packages/services/src/project-storage/remote-policy.ts` (30 lines).
//!
//! A GUARD of two pure checks. Where the host that holds the base is a remote one, a project has
//! exactly one root, that root never changes, and a task works in that root alone. It opens no file
//! and no base, starts nothing and holds no lock.
//!
//! THE OWNER IS THE HOST THAT HOLDS THE BASE. A CALLER MUST NEVER PASS THE HOST THAT A REQUEST
//! NAMES, OR THE GUARD IS PASSED BY: A REQUEST THAT SAYS `local` WOULD PASS EVERYTHING. THIS FILE
//! CANNOT ENFORCE THAT.
//!
//! What is compared, as the original compares it, no stricter and no looser:
//! - An owner that is absent, empty or exactly `local` passes everything. Every other text is a
//!   remote host, `Local` and `local` with a blank among them.
//! - A path is compared TEXT AGAINST TEXT. A slash behind it, other capitals, a `.` inside it, a
//!   path below the root or another form of the same accented letter is another path.
//! - Of a project only the texts of its roots are looked at: not its own host, not whether it is
//!   deleted, not which root is the primary one.
//!
//! Which error wins where two faults meet: for a project's roots their number, then the previous
//! project; for a task the missing project, then the number of the project's roots, then the further
//! directories, then the path. A previous project whose own number of roots is not one answers that
//! the root cannot change, also where its first root is the same.
//!
//! The four errors are fixed codes and hold no path and no id. No type is made here. No deviation.
//!
//! Proven by the 2060 rows of the kinds `roots` and `task` of lanes/t26/remote_policy_probe.out,
//! written by the original (node 26.15.0; 24.14.0, which the original pins, is not measured).

use zc_shared::errors::SharedError;

use super::contract::VirtualProject;

const SINGLE_ROOT_REQUIRED: &str = "project.remote-single-root-required";

fn is_remote(owner_host_id: Option<&str>) -> bool {
    owner_host_id.is_some_and(|owner| !owner.is_empty() && owner != "local")
}

/// Whether a project may have these roots. The limits of a remote host go by the host that holds the
/// base; neither the host that a request names nor a wish to add a missing root may pass them by.
/// `previous` is the project as it stands, absent for a new one.
pub fn assert_remote_project_roots(
    owner_host_id: Option<&str>,
    roots: &[String],
    previous: Option<&VirtualProject>,
) -> Result<(), SharedError> {
    if !is_remote(owner_host_id) {
        return Ok(());
    }
    let [root] = roots else {
        return Err(SharedError::message(SINGLE_ROOT_REQUIRED));
    };
    let unchanged = previous.is_none_or(
        |project| matches!(project.roots.as_slice(), [held] if held.root_path == *root),
    );
    if !unchanged {
        return Err(SharedError::message("project.remote-root-immutable"));
    }
    Ok(())
}

/// Whether a task may work in these directories. Creating, moving and restoring a task share this
/// limit; a pinned execution configuration cannot give a remote session a second directory either.
pub fn assert_remote_task_directories(
    owner_host_id: Option<&str>,
    project: Option<&VirtualProject>,
    workspace_path: &str,
    additional_directories: &[String],
) -> Result<(), SharedError> {
    if !is_remote(owner_host_id) {
        return Ok(());
    }
    let Some(project) = project else {
        return Err(SharedError::message("project.remote-project-required"));
    };
    // The original asks its first check here, without a previous project: that leaves the number.
    let [root] = project.roots.as_slice() else {
        return Err(SharedError::message(SINGLE_ROOT_REQUIRED));
    };
    if !additional_directories.is_empty() {
        return Err(SharedError::message(SINGLE_ROOT_REQUIRED));
    }
    if root.root_path != workspace_path {
        return Err(SharedError::message("project.cwd-not-in-roots"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/remote_policy_probe.out");

    #[derive(Deserialize)]
    struct Row {
        kind: String,
        owner: Option<String>,
        #[serde(default)]
        roots: Vec<String>,
        previous: Option<VirtualProject>,
        project: Option<VirtualProject>,
        #[serde(default)]
        path: String,
        #[serde(default)]
        further: Vec<String>,
        error: Option<String>,
    }

    /// Plays every row of a kind and compares the answers, all failures gathered first.
    fn play(kind: &str, expected: usize, check: impl Fn(&Row) -> Result<(), SharedError>) {
        let mut played = 0;
        let mut wrong = Vec::new();
        for (index, line) in RECORD.lines().enumerate() {
            let row: Row = serde_json::from_str(line).expect("a line of the record is a row");
            if row.kind != kind {
                continue;
            }
            played += 1;
            if check(&row).err().map(|error| error.to_string()) != row.error {
                wrong.push(index + 1);
            }
        }
        assert_eq!(played, expected, "rows of the kind {kind}");
        assert!(
            wrong.is_empty(),
            "{} of {played} rows of the kind {kind} are wrong, the first at the lines {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(8)],
        );
    }

    #[test]
    fn the_roots_of_a_project_are_judged_as_the_originals() {
        play("roots", 485, |row| {
            assert_remote_project_roots(row.owner.as_deref(), &row.roots, row.previous.as_ref())
        });
    }

    #[test]
    fn the_directories_of_a_task_are_judged_as_the_originals() {
        play("task", 1575, |row| {
            assert_remote_task_directories(
                row.owner.as_deref(),
                row.project.as_ref(),
                &row.path,
                &row.further,
            )
        });
    }
}
