//! Port of `apps/zcode-cli/packages/core/src/tool/read-file-state.ts`: keys and lookups of the
//! read-file state the file tools share.

use crate::tool::path_normalization::{ToolPathPlatform, normalize_tool_path_for_comparison};
use crate::tool::types::{ReadFileStateEntry, ReadFileStateMap};

/// The key part of a path.
pub fn create_read_file_state_path_key(file_path: &str, platform: ToolPathPlatform) -> String {
    normalize_tool_path_for_comparison(file_path, platform)
}

/// The key of one read: path, offset (default 1) and limit, joined by NUL.
pub fn create_read_file_state_key(
    file_path: &str,
    offset: Option<i64>,
    limit: Option<i64>,
    platform: ToolPathPlatform,
) -> String {
    [
        create_read_file_state_path_key(file_path, platform),
        offset.unwrap_or(1).to_string(),
        limit.map_or_else(String::new, |limit| limit.to_string()),
    ]
    .join("\0")
}

/// The newest full, uncut read of `file_path`.
pub fn find_strict_full_read_file_state<'a>(
    read_file_state: Option<&'a ReadFileStateMap>,
    file_path: &str,
    platform: ToolPathPlatform,
) -> Option<&'a ReadFileStateEntry> {
    find_latest_read_file_state_by_path(
        read_file_state?,
        file_path,
        platform,
        is_strict_full_read_state,
    )
}

/// The read an edit is checked against (the newest one).
pub fn find_editable_read_file_state<'a>(
    read_file_state: Option<&'a ReadFileStateMap>,
    file_path: &str,
    platform: ToolPathPlatform,
) -> Option<&'a ReadFileStateEntry> {
    find_latest_read_file_state(read_file_state, file_path, platform)
}

/// The newest read of `file_path`, whatever its range. Preferring a full read would let Edit and
/// Write keep checking the modification time against an old full read after a formatter changed
/// the file and the model read a range again, and report a stale file forever; the newest state
/// of the file is the base, and consumers reject a real partial view themselves.
pub fn find_latest_read_file_state<'a>(
    read_file_state: Option<&'a ReadFileStateMap>,
    file_path: &str,
    platform: ToolPathPlatform,
) -> Option<&'a ReadFileStateEntry> {
    find_latest_read_file_state_by_path(read_file_state?, file_path, platform, |_| true)
}

/// A modification time in whole milliseconds.
pub fn normalize_read_file_state_mtime_ms(mtime_ms: Option<f64>) -> Option<f64> {
    mtime_ms.map(f64::floor)
}

fn find_latest_read_file_state_by_path<'a>(
    read_file_state: &'a ReadFileStateMap,
    file_path: &str,
    platform: ToolPathPlatform,
    accepts: impl Fn(&ReadFileStateEntry) -> bool,
) -> Option<&'a ReadFileStateEntry> {
    let path_key = create_read_file_state_path_key(file_path, platform);
    let mut latest: Option<&ReadFileStateEntry> = None;
    let mut latest_read_at = i64::MIN;
    for entry in read_file_state.values() {
        if create_read_file_state_path_key(&entry.path, platform) != path_key || !accepts(entry) {
            continue;
        }
        if entry.read_at < latest_read_at {
            continue;
        }
        latest = Some(entry);
        latest_read_at = entry.read_at;
    }
    latest
}

fn is_strict_full_read_state(entry: &ReadFileStateEntry) -> bool {
    !entry.is_partial_view && entry.offset.unwrap_or(1) <= 1 && entry.limit.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        path: &str,
        offset: Option<i64>,
        limit: Option<i64>,
        read_at: i64,
    ) -> ReadFileStateEntry {
        ReadFileStateEntry {
            path: path.to_string(),
            content: String::new(),
            offset,
            limit,
            is_partial_view: false,
            read_at,
            source_tool: None,
            revision_id: None,
            mtime_ms: None,
            size_bytes: None,
        }
    }

    #[test]
    fn keys_join_path_offset_and_limit() {
        let posix = ToolPathPlatform::Posix;
        assert_eq!(
            create_read_file_state_key("/a//b", None, None, posix),
            "/a/b\u{0}1\u{0}"
        );
        assert_eq!(
            create_read_file_state_key("/a", Some(5), Some(10), posix),
            "/a\u{0}5\u{0}10"
        );
    }

    #[test]
    fn the_newest_read_wins_and_strict_reads_skip_ranges() {
        let posix = ToolPathPlatform::Posix;
        let mut map = ReadFileStateMap::new();
        map.set("full".to_string(), entry("/a", None, None, 10));
        map.set("range".to_string(), entry("/./a", Some(3), Some(4), 20));
        map.set("other".to_string(), entry("/b", None, None, 30));
        assert_eq!(
            find_latest_read_file_state(Some(&map), "/a", posix)
                .unwrap()
                .read_at,
            20
        );
        assert_eq!(
            find_strict_full_read_file_state(Some(&map), "/a", posix)
                .unwrap()
                .read_at,
            10
        );
        assert!(find_latest_read_file_state(None, "/a", posix).is_none());
        assert_eq!(normalize_read_file_state_mtime_ms(Some(12.9)), Some(12.0));
    }
}
