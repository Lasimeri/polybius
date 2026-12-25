//! Port of `packages/shared/src/workspaceFileEntriesCodec.ts` (82 lines): the files of a workspace
//! as one text, a line `type<tab>relative path` for each. The name is the last part of the path and
//! the full path is made from the root, so neither is written. A tab, a line feed and a backslash of
//! a name are escaped.
//!
//! Difference: a length is counted in bytes where the original counts UTF-16 units; that touches
//! [`WORKSPACE_FILE_ENTRIES_CHUNK_SIZE`] alone, a target size for a caller that sends the text in
//! parts.
//!
//! Proven by the rows `constant`, `pack` and `unpack` of lanes/t26/file_search_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

use crate::protocol::{FileEntryType, WorkspaceFileEntry};

const FIELD_SEPARATOR: char = '\t';
const LINE_SEPARATOR: char = '\n';

/// The target size of one part when the text is sent in parts.
pub const WORKSPACE_FILE_ENTRIES_CHUNK_SIZE: usize = 4_000_000;

fn escape_field(value: &str, out: &mut String) {
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            other => out.push(other),
        }
    }
}

/// A backslash before the end of a line of JavaScript stays: its pattern's dot does not match one.
fn unescape_field(value: &str) -> String {
    let mut plain = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            plain.push(character);
            continue;
        }
        match characters.next() {
            Some('t') => plain.push('\t'),
            Some('n') => plain.push('\n'),
            Some(end @ ('\n' | '\r' | '\u{2028}' | '\u{2029}')) => plain.extend(['\\', end]),
            Some(other) => plain.push(other),
            None => plain.push('\\'),
        }
    }
    plain
}

pub fn pack_workspace_file_entries(entries: &[WorkspaceFileEntry]) -> String {
    let mut packed = String::new();
    for (index, entry) in entries.iter().enumerate() {
        if index > 0 {
            packed.push(LINE_SEPARATOR);
        }
        packed.push_str(match entry.type_ {
            FileEntryType::File => "file",
            FileEntryType::Directory => "directory",
        });
        packed.push(FIELD_SEPARATOR);
        escape_field(&entry.relative_path, &mut packed);
    }
    packed
}

/// A line without a tab is passed over; a type that is not `directory` is a file.
pub fn unpack_workspace_file_entries(packed: &str, root_path: &str) -> Vec<WorkspaceFileEntry> {
    let windows = root_path.contains('\\');
    let mut prefix = root_path.to_owned();
    if !root_path.ends_with(['/', '\\']) {
        prefix.push(if windows { '\\' } else { '/' });
    }
    let fields = packed
        .split(LINE_SEPARATOR)
        .filter_map(|line| line.split_once(FIELD_SEPARATOR));
    fields
        .map(|(type_, field)| {
            let relative_path = unescape_field(field);
            let name = relative_path.rsplit('/').next().unwrap_or_default();
            let mut path = prefix.clone();
            if windows {
                path.push_str(&relative_path.replace('/', "\\"));
            } else {
                path.push_str(&relative_path);
            }
            WorkspaceFileEntry {
                name: name.to_owned(),
                path,
                type_: match type_ {
                    "directory" => FileEntryType::Directory,
                    _ => FileEntryType::File,
                },
                relative_path,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/file_search_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    fn entries(value: &Value) -> Vec<WorkspaceFileEntry> {
        serde_json::from_value(value.clone()).expect("a list of entries")
    }

    #[test]
    fn entries_are_packed_as_in_the_original() {
        for (at, row) in rows("pack", 5).iter().enumerate() {
            let packed = pack_workspace_file_entries(&entries(&row["entries"]));
            assert_eq!(packed, row["answer"], "row {at}");
        }
        let chunk = &rows("constant", 1)[0]["chunk"];
        assert_eq!(*chunk, WORKSPACE_FILE_ENTRIES_CHUNK_SIZE);
    }

    #[test]
    fn entries_are_unpacked_as_in_the_original() {
        for (at, row) in rows("unpack", 19).iter().enumerate() {
            let text = |member: &str| row[member].as_str().expect("a text").to_owned();
            let answer = unpack_workspace_file_entries(&text("packed"), &text("root"));
            assert_eq!(answer, entries(&row["answer"]), "row {at}");
        }
    }
}
