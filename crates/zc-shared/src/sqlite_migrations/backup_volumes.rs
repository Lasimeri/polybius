//! Port of `packages/shared/src/sqlite-migrations/backup-volumes.ts`: the mounted volumes that
//! may hold migration backups.
//!
//! The TypeScript function is `async` over `node:fs/promises`; here it blocks. `process.platform`
//! is the compile target.

use std::collections::HashSet;
use std::path::Path;

/// The directory created on a volume for migration backups.
const BACKUP_DIRECTORY_NAME: &str = ".zcode-migration-backups";

/// Probes mounted volumes only when the preferred volume is unavailable; it mounts no device and
/// scans no user content.
pub fn discover_backup_volumes() -> Vec<String> {
    let roots: Vec<String> = if cfg!(windows) {
        (0..26u8)
            .map(|index| format!("{}:\\", char::from(b'A' + index)))
            .collect()
    } else if cfg!(target_os = "macos") {
        match std::fs::read_dir("/Volumes") {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .map(|entry| join("/Volumes", &entry.file_name().to_string_lossy()))
                .collect(),
            Err(_) => Vec::new(),
        }
    } else {
        let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        mount_points_from_mountinfo(&mounts)
    };
    let mut seen = HashSet::new();
    roots
        .into_iter()
        .filter(|root| seen.insert(root.clone()))
        .filter(|root| std::fs::metadata(root).is_ok_and(|info| info.is_dir()))
        .map(|root| join(&root, BACKUP_DIRECTORY_NAME))
        .collect()
}

/// The mount points under `/mnt`, `/media` and `/run/media` of a `/proc/self/mountinfo` text,
/// with the octal escapes (`\040` for a space) decoded.
fn mount_points_from_mountinfo(mounts: &str) -> Vec<String> {
    mounts
        .split('\n')
        .map(|line| line.split(' ').nth(4).unwrap_or(""))
        .map(decode_octal_escapes)
        .filter(|path| {
            ["/mnt/", "/media/", "/run/media/"]
                .iter()
                .any(|prefix| path.starts_with(prefix))
        })
        .collect()
}

/// `path.replace(/\\([0-7]{3})/g, (_, octal) => String.fromCharCode(parseInt(octal, 8)))`.
fn decode_octal_escapes(path: &str) -> String {
    let chars: Vec<char> = path.chars().collect();
    let mut out = String::with_capacity(path.len());
    let mut index = 0;
    while index < chars.len() {
        let digits = chars.get(index + 1..index + 4);
        match digits {
            Some(digits)
                if chars[index] == '\\' && digits.iter().all(|c| ('0'..='7').contains(c)) =>
            {
                let code = digits
                    .iter()
                    .fold(0u32, |acc, c| acc * 8 + (*c as u32 - '0' as u32));
                // At most 0o777 = 511: always a valid scalar value.
                out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                index += 4;
            }
            _ => {
                out.push(chars[index]);
                index += 1;
            }
        }
    }
    out
}

/// `path.join(root, name)` for an absolute root.
fn join(root: &str, name: &str) -> String {
    Path::new(root).join(name).to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_removable_mount_points_from_mountinfo() {
        let mountinfo = "22 1 259:2 / / rw,relatime - ext4 /dev/nvme0n1p2 rw\n\
            90 22 8:17 / /media/user/My\\040Disk rw - exfat /dev/sdb1 rw\n\
            91 22 8:33 / /run/media/user/USB rw - vfat /dev/sdc1 rw\n\
            92 22 8:49 / /mnt/data rw - xfs /dev/sdd1 rw\n\
            93 22 0:50 / /home/user/mnt/x rw - tmpfs tmpfs rw\n";
        assert_eq!(
            mount_points_from_mountinfo(mountinfo),
            vec![
                "/media/user/My Disk".to_owned(),
                "/run/media/user/USB".to_owned(),
                "/mnt/data".to_owned()
            ]
        );
    }

    #[test]
    fn decodes_only_three_digit_octal_escapes() {
        assert_eq!(
            decode_octal_escapes("a\\040b\\134c\\08d\\1"),
            "a b\\c\\08d\\1"
        );
    }

    #[test]
    fn every_result_is_a_backup_directory() {
        for path in discover_backup_volumes() {
            assert!(path.ends_with(BACKUP_DIRECTORY_NAME));
        }
    }
}
