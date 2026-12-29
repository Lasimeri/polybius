//! Port of `packages/services/src/symlinkPointsToTarget.ts` (34 lines), but for its win32 branch.
//!
//! Every failure answers false: a path that does not exist, a dangling link, a loop, an entry that
//! is no link.
//!
//! NOT PORTED: lines 18 to 24, for win32 alone. They read the target of a directory junction that
//! `lstat` does not report as a link.
//!
//! KEPT AS THE ORIGINAL HAS IT: a relative link is joined to the directory of `link_path` as text,
//! so `..` drops a name and does not follow it. When `link_path` itself leads through a linked
//! directory, the answer can differ from what the kernel would resolve, in both directions (the
//! rows of `hub/door/up`).
//!
//! RECORDED DEVIATIONS, each with a `difference` row:
//! - The two real paths are compared by their bytes. The original compares them as decoded text, so
//!   that two directories whose names are not UTF-8 can count as one: a wrong true, which tells a
//!   caller that a link of someone else is its own.
//! - A link whose text is not UTF-8 answers false. The original decodes it with replacement
//!   characters and follows what comes out, which can be another directory.
//!
//! It takes no cancel token: at most four calls of the file system and no wait of its own.
//!
//! Proven by the `case` and `difference` rows of lanes/t26/symlink_points_to_target_probe.out
//! (node 26.15.0; 24.14.0, which the original pins, is not measured).

use std::fs;

use zc_libs::posix_path::{dirname, is_absolute, join};

/// Whether `link_path` is a link that leads to the same real path as `target_path`.
pub fn symlink_points_to_target(link_path: &str, target_path: &str) -> bool {
    let Ok(target_real) = fs::canonicalize(target_path) else {
        return false;
    };
    if !fs::symlink_metadata(link_path).is_ok_and(|entry| entry.is_symlink()) {
        return false;
    }
    let Ok(raw_linked) = fs::read_link(link_path) else {
        return false;
    };
    let Some(raw_linked) = raw_linked.to_str() else {
        return false;
    };
    let linked_path = if is_absolute(raw_linked) {
        raw_linked.to_string()
    } else {
        join(&[&dirname(link_path), raw_linked])
    };
    fs::canonicalize(linked_path)
        .is_ok_and(|linked_real| linked_real.as_os_str() == target_real.as_os_str())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    use serde_json::Value;

    use super::symlink_points_to_target;

    const RECORD: &str = include_str!("../../../lanes/t26/symlink_points_to_target_probe.out");

    /// A directory beside the test executable that goes when the test ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let executable = std::env::current_exe().expect("the test executable has a path");
            let name = format!("symlink-points-to-target-{}", std::process::id());
            let directory = executable.with_file_name(name);
            fs::create_dir(&directory).expect("the scratch directory is new");
            Self(directory)
        }

        fn text(&self) -> &str {
            self.0.to_str().expect("the build directory is UTF-8")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn text<'a>(row: &'a Value, member: &str) -> &'a str {
        row[member].as_str().expect("the member is a text")
    }

    /// A path of an `entry` row: `%FE` stands for the byte 0xFE.
    fn entry_path(written: &str) -> PathBuf {
        let mut parts = written.split('%');
        let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
        for part in parts {
            bytes.push(u8::from_str_radix(&part[..2], 16).expect("two hex digits"));
            bytes.extend_from_slice(&part.as_bytes()[2..]);
        }
        PathBuf::from(OsString::from_vec(bytes))
    }

    fn make_tree(root: &Path) {
        for row in rows("entry") {
            let place = root.join(entry_path(text(&row, "path")));
            match text(&row, "entry") {
                "directory" => fs::create_dir_all(place).expect("a directory is made"),
                "file" => fs::write(place, "plain\n").expect("a file is made"),
                "link" => {
                    let to = text(&row, "to");
                    let to = match to.strip_prefix("SCRATCH/") {
                        Some(inside) => root.join(entry_path(inside)),
                        None => entry_path(to),
                    };
                    symlink(to, place).expect("a link is made");
                }
                _ => panic!("an entry of an unknown kind"),
            }
        }
    }

    /// The rows of `kind` whose answer is not the one under `expected`, by their paths in the tree.
    fn wrong(kind: &str, expected: &str, root: &str) -> Vec<String> {
        let rows = rows(kind);
        assert!(!rows.is_empty());
        rows.iter()
            .filter(|row| {
                let link = text(row, "link").replace("SCRATCH", root);
                let target = text(row, "target").replace("SCRATCH", root);
                row[expected] != symlink_points_to_target(&link, &target)
            })
            .map(|row| format!("{} to {}", row["link"], row["target"]))
            .collect()
    }

    #[test]
    fn a_link_points_to_its_target_as_in_the_rows() {
        let scratch = Scratch::new();
        make_tree(&scratch.0);
        let mut failed = wrong("case", "answer", scratch.text());
        failed.extend(wrong("difference", "port", scratch.text()));
        assert!(
            failed.is_empty(),
            "{} cases: {}",
            failed.len(),
            failed.join("; ")
        );
    }
}
