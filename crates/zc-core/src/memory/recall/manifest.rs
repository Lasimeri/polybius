//! Port of `apps/zcode-cli/packages/core/src/memory/recall/manifest.ts` (169 lines): the list of
//! memory files under the memory root (newest first, at most 200) with the description and type
//! of their YAML front matter, and the manifest message the selector conversation starts with.
//!
//! Differences from the original:
//! - `signal?: AbortSignal` is the `cancel` token of each input; the inputs are
//!   [`ScanMemoryManifestInput`] and [`GetMemoryRecallManifestInput`].
//! - `Promise.allSettled` over the files is `zc_rt::par::par_map` with at most
//!   [`MANIFEST_READ_CONCURRENCY`] reads at once (the results and their order are the same);
//!   the `Promise.all` of one file's `stat` and preview read runs them one after the other.
//! - The sort by `mtimeMs` uses `f64::total_cmp` (a file time is never `NaN`).
//! - `getMemoryRecallManifest` returns a copy of the state's manifest.
//! - `parse` of the `yaml` package is `zc_libs::yaml::parse`; `isRecord` is `Value::as_object`.
//!
//! Every expected value in the tests is pinned by `lanes/t8/step6_probe.ts`.

use serde_json::Value;
use zc_contracts::interfaces::file_system_port::{
    FileSystemListDirectoryRequest, FileSystemNodeKind, FileSystemOperationOptions, FileSystemPort,
    FileSystemPortError, FileSystemReadTextRangeRequest, FileSystemStatRequest,
};
use zc_contracts::model::index::{
    ModelCacheControl, ModelCacheControlType, ModelInputMessage, ModelMessageContent,
    ModelMessageRole,
};
use zc_rt::CancelToken;
use zc_rt::par::par_map;

use super::types::{MEMORY_RECALL_TYPES, MemoryManifestEntry, MemoryRecallState, MemoryRecallType};
use crate::tool::path_normalization::{posix_basename, posix_relative};

const MANIFEST_FILE_LIMIT: usize = 200;
const MANIFEST_PREVIEW_LINE_LIMIT: i64 = 30;
/// How many manifest files are read at once (`Promise.allSettled` starts them all; threads are
/// bounded here).
const MANIFEST_READ_CONCURRENCY: usize = 16;

/// The input of [`scan_memory_manifest`].
#[derive(Clone, Copy)]
pub struct ScanMemoryManifestInput<'a> {
    /// `fileSystem`
    pub file_system: &'a dyn FileSystemPort,
    /// `rootDir`
    pub root_dir: &'a str,
    /// `signal`
    pub cancel: &'a CancelToken,
}

/// `scanMemoryManifest`: every memory file under the root, newest first, at most 200; an
/// unreadable root gives the empty list, an unreadable file is left out.
pub fn scan_memory_manifest(input: ScanMemoryManifestInput<'_>) -> Vec<MemoryManifestEntry> {
    let paths = match collect_memory_paths(input.file_system, input.root_dir, input.cancel) {
        Ok(paths) => paths,
        Err(_) => return Vec::new(),
    };
    let settled = par_map(paths, MANIFEST_READ_CONCURRENCY, |file_path| {
        read_manifest_entry(input.file_system, input.root_dir, &file_path, input.cancel)
    });
    let mut entries: Vec<MemoryManifestEntry> =
        settled.into_iter().filter_map(Result::ok).collect();
    entries.sort_by(|left, right| right.mtime_ms.total_cmp(&left.mtime_ms));
    entries.truncate(MANIFEST_FILE_LIMIT);
    entries
}

/// The input of [`get_memory_recall_manifest`].
pub struct GetMemoryRecallManifestInput<'a> {
    /// `fileSystem`
    pub file_system: &'a dyn FileSystemPort,
    /// `rootDir`
    pub root_dir: &'a str,
    /// `signal`
    pub cancel: &'a CancelToken,
    /// `state`
    pub state: &'a mut MemoryRecallState,
}

/// `getMemoryRecallManifest`: the state's manifest, or a fresh scan that a non-empty result
/// stores in the state together with the selector's first message.
pub fn get_memory_recall_manifest(
    input: GetMemoryRecallManifestInput<'_>,
) -> Vec<MemoryManifestEntry> {
    if let Some(manifest) = input
        .state
        .manifest
        .as_ref()
        .filter(|manifest| !manifest.is_empty())
    {
        return manifest.clone();
    }

    let manifest = scan_memory_manifest(ScanMemoryManifestInput {
        file_system: input.file_system,
        root_dir: input.root_dir,
        cancel: input.cancel,
    });
    if input.cancel.is_cancelled() {
        return Vec::new();
    }
    if !manifest.is_empty() {
        input.state.manifest = Some(manifest.clone());
        input.state.selector_messages = Some(vec![create_manifest_message(&manifest)]);
    }
    manifest
}

/// `formatMemoryManifest`: one line per entry, `- [type] filename (ISO time): description`.
pub fn format_memory_manifest(manifest: &[MemoryManifestEntry]) -> String {
    manifest
        .iter()
        .map(|entry| {
            let type_ = entry
                .type_
                .map(|type_| format!("[{}] ", type_.as_str()))
                .unwrap_or_default();
            // `new Date(ms)` truncates a fractional time value toward zero.
            let timestamp = zc_json::date::to_iso(entry.mtime_ms as i64);
            let base = format!("- {type_}{} ({timestamp})", entry.filename);
            match entry.description.as_deref() {
                Some(description) if !description.is_empty() => {
                    format!("{base}: {description}")
                }
                _ => base,
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn create_manifest_message(manifest: &[MemoryManifestEntry]) -> ModelInputMessage {
    ModelInputMessage {
        role: ModelMessageRole::User,
        content: ModelMessageContent::Text(format!(
            "Available memories:\n{}",
            format_memory_manifest(manifest)
        )),
        cache_control: Some(ModelCacheControl {
            type_: ModelCacheControlType::Ephemeral,
            ttl: None,
            scope: None,
        }),
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }
}

fn collect_memory_paths(
    file_system: &dyn FileSystemPort,
    directory: &str,
    cancel: &CancelToken,
) -> Result<Vec<String>, FileSystemPortError> {
    let options = FileSystemOperationOptions::default();
    let listed = file_system.list_directory(
        &FileSystemListDirectoryRequest {
            path: directory.to_string(),
            trace: None,
        },
        &options,
        cancel,
    )?;
    let mut paths: Vec<String> = Vec::new();

    for entry in &listed.entries {
        if entry.kind == FileSystemNodeKind::Directory {
            paths.extend(collect_memory_paths(file_system, &entry.path, cancel)?);
            continue;
        }
        if entry.kind == FileSystemNodeKind::File {
            if is_memory_candidate(&entry.path) {
                paths.push(entry.path.clone());
            }
            continue;
        }
        if entry.kind != FileSystemNodeKind::Symlink || !is_memory_candidate(&entry.path) {
            continue;
        }

        // A single dead file symlink, like a single unreadable memory file, does not affect the
        // other manifest entries.
        if let Ok(target) = file_system.stat(
            &FileSystemStatRequest {
                path: entry.path.clone(),
                trace: None,
            },
            &options,
            cancel,
        ) && target.kind == FileSystemNodeKind::File
        {
            paths.push(entry.path.clone());
        }
    }

    Ok(paths)
}

fn is_memory_candidate(file_path: &str) -> bool {
    file_path.ends_with(".md") && posix_basename(file_path, None) != "MEMORY.md"
}

fn read_manifest_entry(
    file_system: &dyn FileSystemPort,
    root_dir: &str,
    file_path: &str,
    cancel: &CancelToken,
) -> Result<MemoryManifestEntry, FileSystemPortError> {
    let options = FileSystemOperationOptions::default();
    let stat = file_system.stat(
        &FileSystemStatRequest {
            path: file_path.to_string(),
            trace: None,
        },
        &options,
        cancel,
    )?;
    let preview = file_system.read_text_file_range(
        &FileSystemReadTextRangeRequest {
            path: file_path.to_string(),
            encoding: None,
            offset_line: Some(0),
            limit_lines: Some(MANIFEST_PREVIEW_LINE_LIMIT),
            max_bytes: None,
            trace: None,
        },
        &options,
        cancel,
    )?;
    let frontmatter = parse_memory_frontmatter(&preview.content);
    Ok(MemoryManifestEntry {
        description: frontmatter.description,
        file_path: file_path.to_string(),
        filename: posix_relative(root_dir, file_path)
            .split(std::path::MAIN_SEPARATOR_STR)
            .collect::<Vec<_>>()
            .join("/"),
        mtime_ms: stat.mtime_ms.unwrap_or(0.0),
        type_: frontmatter.type_,
    })
}

/// What `parseMemoryFrontmatter` returns.
#[derive(Default)]
struct MemoryFrontmatter {
    description: Option<String>,
    type_: Option<MemoryRecallType>,
}

fn parse_memory_frontmatter(content: &str) -> MemoryFrontmatter {
    let normalized = content
        .strip_prefix('\u{feff}')
        .unwrap_or(content)
        .replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    if lines[0] != "---" {
        return MemoryFrontmatter::default();
    }

    let Some(end) = lines
        .iter()
        .skip(1)
        .position(|line| *line == "---")
        .map(|index| index + 1)
    else {
        return MemoryFrontmatter::default();
    };
    let parsed = match zc_libs::yaml::parse(&lines[1..end].join("\n")) {
        Ok(parsed) => parsed,
        Err(_) => return MemoryFrontmatter::default(),
    };
    let Some(parsed) = parsed.as_object() else {
        return MemoryFrontmatter::default();
    };

    let description = parsed
        .get("description")
        .and_then(Value::as_str)
        .map(str::to_string);
    let metadata = parsed.get("metadata").and_then(Value::as_object);
    let type_candidate = match metadata.and_then(|metadata| metadata.get("type")) {
        Some(type_) if !type_.is_null() => Some(type_),
        _ => parsed.get("type"),
    };
    let type_ = type_candidate.and_then(is_memory_recall_type);
    MemoryFrontmatter {
        description: description.filter(|description| !description.is_empty()),
        type_,
    }
}

fn is_memory_recall_type(value: &Value) -> Option<MemoryRecallType> {
    let value = value.as_str()?;
    MEMORY_RECALL_TYPES
        .into_iter()
        .find(|type_| type_.as_str() == value)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;

    use zc_contracts::interfaces::file_system_port::*;

    use super::*;

    /// One node of [`MemoryTestFileSystem`] (the probe's `Node`).
    pub(crate) enum TestNode {
        File {
            text: String,
            mtime_ms: Option<f64>,
            revision: Option<String>,
            fail_read: bool,
            fail_stat: bool,
        },
        Directory(Vec<String>),
        /// The target's kind; `None` is a dead link.
        Symlink(Option<FileSystemNodeKind>),
    }

    impl TestNode {
        pub(crate) fn file(text: &str, mtime_ms: Option<f64>) -> TestNode {
            TestNode::File {
                text: text.to_string(),
                mtime_ms,
                revision: None,
                fail_read: false,
                fail_stat: false,
            }
        }
    }

    /// The probe's `makeFs`: a file system of plain nodes keyed by absolute path.
    #[derive(Default)]
    pub(crate) struct MemoryTestFileSystem {
        pub(crate) nodes: HashMap<String, TestNode>,
    }

    impl MemoryTestFileSystem {
        pub(crate) fn with(mut self, path: &str, node: TestNode) -> Self {
            self.nodes.insert(path.to_string(), node);
            self
        }
    }

    fn failure(message: String) -> FileSystemPortError {
        FileSystemPortError::new(FileSystemErrorDetails {
            code: FileSystemErrorCode::NotFound,
            path: None,
            message,
            cause: None,
        })
    }

    macro_rules! unused {
        ($name:ident, $request:ty, $result:ty) => {
            fn $name(
                &self,
                _request: &$request,
                _options: &FileSystemOperationOptions,
                _cancel: &CancelToken,
            ) -> Result<$result, FileSystemPortError> {
                Err(failure("unused".to_string()))
            }
        };
    }

    impl FileSystemPort for MemoryTestFileSystem {
        unused!(
            create_directory,
            FileSystemCreateDirectoryRequest,
            FileSystemCreateDirectoryResult
        );
        unused!(
            read_text_file,
            FileSystemReadTextRequest,
            FileSystemReadTextResult
        );
        unused!(
            read_binary_file,
            FileSystemReadBytesRequest,
            FileSystemReadBytesResult
        );
        unused!(
            write_text_file,
            FileSystemWriteTextRequest,
            FileSystemWriteTextResult
        );
        unused!(
            remove_file,
            FileSystemRemoveFileRequest,
            FileSystemRemoveFileResult
        );
        unused!(
            search_files,
            FileSystemSearchFilesRequest,
            FileSystemSearchFilesResult
        );
        unused!(
            search_text,
            FileSystemSearchTextRequest,
            FileSystemSearchTextResult
        );

        fn list_directory(
            &self,
            request: &FileSystemListDirectoryRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemListDirectoryResult, FileSystemPortError> {
            let Some(TestNode::Directory(names)) = self.nodes.get(&request.path) else {
                return Err(failure(format!("not a directory: {}", request.path)));
            };
            let entries: Vec<FileSystemListDirectoryEntry> = names
                .iter()
                .map(|name| {
                    let path = format!("{}/{name}", request.path);
                    let kind = match self.nodes.get(&path) {
                        Some(TestNode::File { .. }) => FileSystemNodeKind::File,
                        Some(TestNode::Directory(_)) => FileSystemNodeKind::Directory,
                        Some(TestNode::Symlink(_)) => FileSystemNodeKind::Symlink,
                        None => FileSystemNodeKind::Other,
                    };
                    FileSystemListDirectoryEntry {
                        kind,
                        name: name.clone(),
                        path,
                    }
                })
                .collect();
            Ok(FileSystemListDirectoryResult {
                duration_ms: 0,
                num_entries: entries.len() as i64,
                entries,
                path: request.path.clone(),
            })
        }

        fn stat(
            &self,
            request: &FileSystemStatRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemStatResult, FileSystemPortError> {
            let (kind, mtime_ms) = match self.nodes.get(&request.path) {
                None => return Err(failure(format!("missing: {}", request.path))),
                Some(TestNode::Symlink(None)) => {
                    return Err(failure(format!("broken: {}", request.path)));
                }
                Some(TestNode::Symlink(Some(kind))) => (*kind, None),
                Some(TestNode::File {
                    fail_stat: true, ..
                }) => return Err(failure(format!("stat failed: {}", request.path))),
                Some(TestNode::File { mtime_ms, .. }) => (FileSystemNodeKind::File, *mtime_ms),
                Some(TestNode::Directory(_)) => (FileSystemNodeKind::Directory, None),
            };
            Ok(FileSystemStatResult {
                path: request.path.clone(),
                kind,
                size_bytes: 0,
                mtime_ms,
                revision: None,
            })
        }

        fn read_text_file_range(
            &self,
            request: &FileSystemReadTextRangeRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemReadTextRangeResult, FileSystemPortError> {
            let (content, total_lines, size_bytes, revision) = match self.nodes.get(&request.path) {
                Some(TestNode::Symlink(Some(FileSystemNodeKind::File))) => {
                    ("symlinked body".to_string(), 1, 14, None)
                }
                Some(TestNode::File {
                    fail_read: true, ..
                }) => return Err(failure(format!("read failed: {}", request.path))),
                Some(TestNode::File { text, revision, .. }) => {
                    let lines: Vec<&str> = text.split('\n').collect();
                    let limit = request.limit_lines.unwrap_or(i64::MAX) as usize;
                    (
                        lines[..lines.len().min(limit)].join("\n"),
                        lines.len() as i64,
                        text.len() as i64,
                        revision.clone(),
                    )
                }
                _ => return Err(failure(format!("unreadable: {}", request.path))),
            };
            Ok(FileSystemReadTextRangeResult {
                path: request.path.clone(),
                line_count: content.split('\n').count() as i64,
                content,
                encoding: FileSystemTextEncoding::Utf8,
                line_endings: None,
                bytes_read: size_bytes,
                size_bytes,
                truncated: false,
                start_line: 1,
                total_lines,
                revision: revision.map(|id| FileSystemRevision {
                    id,
                    mtime_ms: None,
                    size_bytes: None,
                    hash: None,
                }),
            })
        }
    }

    fn file(text: &str, mtime_ms: f64) -> TestNode {
        TestNode::file(text, Some(mtime_ms))
    }

    fn names(names: &[&str]) -> TestNode {
        TestNode::Directory(names.iter().map(|name| name.to_string()).collect())
    }

    /// The probe's `manifestFs`.
    fn manifest_fs() -> MemoryTestFileSystem {
        MemoryTestFileSystem::default()
            .with(
                "/r",
                names(&[
                    "MEMORY.md",
                    "a.md",
                    "sub",
                    "notes.txt",
                    "link.md",
                    "broken.md",
                    "dirlink.md",
                    "bad.md",
                    "other",
                ]),
            )
            .with("/r/MEMORY.md", file("index", 9.0))
            .with(
                "/r/a.md",
                file(
                    "---\ndescription: Alpha facts\nmetadata:\n  type: feedback\ntype: user\n---\nbody",
                    1_600_000_000_000.7,
                ),
            )
            .with("/r/sub", names(&["b.md", "c.md", "d.md", "e.md", "f.md"]))
            .with(
                "/r/sub/b.md",
                file(
                    "\u{feff}---\r\ntype: project\r\ndescription: ''\r\n---\r\n",
                    1_700_000_000_000.0,
                ),
            )
            .with(
                "/r/sub/c.md",
                file(
                    "---\ndescription: [not, a, string]\ntype: bogus\n---",
                    1_650_000_000_000.0,
                ),
            )
            .with(
                "/r/sub/d.md",
                file("---\ndescription: no end\n", 1_640_000_000_000.0),
            )
            .with(
                "/r/sub/e.md",
                file("---\n: : bad yaml [\n---\n", 1_630_000_000_000.0),
            )
            .with(
                "/r/sub/f.md",
                TestNode::file(
                    "---\nmetadata: { type: null }\ntype: reference\ndescription: Ref\n---\n",
                    None,
                ),
            )
            .with("/r/notes.txt", file("not memory", 5.0))
            .with("/r/link.md", TestNode::Symlink(Some(FileSystemNodeKind::File)))
            .with("/r/broken.md", TestNode::Symlink(None))
            .with(
                "/r/dirlink.md",
                TestNode::Symlink(Some(FileSystemNodeKind::Directory)),
            )
            .with(
                "/r/bad.md",
                TestNode::File {
                    text: "x".to_string(),
                    mtime_ms: Some(7.0),
                    revision: None,
                    fail_read: false,
                    fail_stat: true,
                },
            )
    }

    fn entry(
        description: Option<&str>,
        file_path: &str,
        filename: &str,
        mtime_ms: f64,
        type_: Option<MemoryRecallType>,
    ) -> MemoryManifestEntry {
        MemoryManifestEntry {
            description: description.map(str::to_string),
            file_path: file_path.to_string(),
            filename: filename.to_string(),
            mtime_ms,
            type_,
        }
    }

    const MANIFEST_TEXT: &str = "- [project] sub/b.md (2023-11-14T22:13:20.000Z)\n- sub/c.md (2022-04-15T05:20:00.000Z)\n- sub/d.md (2021-12-20T11:33:20.000Z)\n- sub/e.md (2021-08-26T17:46:40.000Z)\n- [feedback] a.md (2020-09-13T12:26:40.000Z): Alpha facts\n- [reference] sub/f.md (1970-01-01T00:00:00.000Z): Ref\n- link.md (1970-01-01T00:00:00.000Z)";

    // The probe's `manifest`, `manifest_text` and `manifest_missing_root`.
    #[test]
    fn the_scan_equals_the_original() {
        let fs = manifest_fs();
        let cancel = CancelToken::new();
        let manifest = scan_memory_manifest(ScanMemoryManifestInput {
            file_system: &fs,
            root_dir: "/r",
            cancel: &cancel,
        });
        assert_eq!(
            manifest,
            [
                entry(
                    None,
                    "/r/sub/b.md",
                    "sub/b.md",
                    1_700_000_000_000.0,
                    Some(MemoryRecallType::Project)
                ),
                entry(None, "/r/sub/c.md", "sub/c.md", 1_650_000_000_000.0, None),
                entry(None, "/r/sub/d.md", "sub/d.md", 1_640_000_000_000.0, None),
                entry(None, "/r/sub/e.md", "sub/e.md", 1_630_000_000_000.0, None),
                entry(
                    Some("Alpha facts"),
                    "/r/a.md",
                    "a.md",
                    1_600_000_000_000.7,
                    Some(MemoryRecallType::Feedback)
                ),
                entry(
                    Some("Ref"),
                    "/r/sub/f.md",
                    "sub/f.md",
                    0.0,
                    Some(MemoryRecallType::Reference)
                ),
                entry(None, "/r/link.md", "link.md", 0.0, None),
            ]
        );
        assert_eq!(format_memory_manifest(&manifest), MANIFEST_TEXT);
        let missing = scan_memory_manifest(ScanMemoryManifestInput {
            file_system: &fs,
            root_dir: "/nope",
            cancel: &cancel,
        });
        assert!(missing.is_empty());
    }

    // The probe's `state_after_scan` and `state_empty_scan`.
    #[test]
    fn the_recall_manifest_fills_the_state_like_the_original() {
        let fs = manifest_fs();
        let cancel = CancelToken::new();
        let mut state = MemoryRecallState::default();
        let manifest = get_memory_recall_manifest(GetMemoryRecallManifestInput {
            file_system: &fs,
            root_dir: "/r",
            cancel: &cancel,
            state: &mut state,
        });
        assert_eq!(manifest.len(), 7);
        assert_eq!(state.manifest.as_ref().map(Vec::len), Some(7));
        let messages = state
            .selector_messages
            .as_ref()
            .expect("a non-empty scan stores the selector's first message");
        assert_eq!(
            zc_json::stringify::stringify(messages).expect("messages serialize"),
            zc_json::stringify::to_string(&serde_json::json!([{
                "role": "user",
                "content": format!("Available memories:\n{MANIFEST_TEXT}"),
                "cacheControl": { "type": "ephemeral" },
            }]))
        );
        // A second call answers from the state, even when the root is gone.
        let again = get_memory_recall_manifest(GetMemoryRecallManifestInput {
            file_system: &fs,
            root_dir: "/nope",
            cancel: &cancel,
            state: &mut state,
        });
        assert_eq!(again, manifest);

        let mut empty_state = MemoryRecallState::default();
        let empty = get_memory_recall_manifest(GetMemoryRecallManifestInput {
            file_system: &fs,
            root_dir: "/nope",
            cancel: &cancel,
            state: &mut empty_state,
        });
        assert!(empty.is_empty());
        assert_eq!(empty_state, MemoryRecallState::default());
    }
}
