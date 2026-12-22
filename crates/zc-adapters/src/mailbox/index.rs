//! Port of `apps/zcode-cli/packages/adapters/src/mailbox/index.ts` (80 lines): the file system
//! session mailbox. Each session has `<rootDir>/<sessionId>/unread/*.json` and `.../read/`;
//! draining reads the unread envelopes in name order and moves each one to `read/`.
//!
//! Differences: blocking (`std::fs`) instead of promises; `signal.throwIfAborted()` is
//! `cancel.check()`. An error is `PortError::Failed` with the original's name and message where
//! the original makes the message (`Invalid session id: ..`, `Session mailbox path escapes
//! root: ..`, `Invalid session mailbox envelope`); a JSON syntax error is named `SyntaxError`
//! with serde's message, a file system error is named `Error` with the operating system's
//! message (node's reads `ENOENT: no such file or directory, ...`). The original returns the
//! parsed object as it is, unknown keys included; [`SessionMailboxEnvelope`] keeps the six keys
//! of the contract.

use std::path::{Path, PathBuf};

use serde_json::Value;
use zc_contracts::interfaces::session_mailbox_port::{
    DrainUnreadInput, SessionMailboxEnvelope, SessionMailboxEnvelopeVersion, SessionMailboxPort,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_rt::CancelToken;

use crate::context::index::resolve;

/// `NodeSessionMailboxOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSessionMailboxOptions {
    pub root_dir: String,
}

/// `NodeSessionMailboxAdapter`.
#[derive(Debug, Clone)]
pub struct NodeSessionMailboxAdapter {
    options: NodeSessionMailboxOptions,
}

/// `"read" | "unread"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MailboxKind {
    Read,
    Unread,
}

impl NodeSessionMailboxAdapter {
    /// `new NodeSessionMailboxAdapter(options)`.
    pub fn new(options: NodeSessionMailboxOptions) -> NodeSessionMailboxAdapter {
        NodeSessionMailboxAdapter { options }
    }

    /// `sessionDir`: `<rootDir>/<sessionId>/<kind>`, resolved; the id must match
    /// `^sess_[A-Za-z0-9._-]+$` and the directory must lie below the root.
    fn session_dir(&self, session_id: &str, kind: MailboxKind) -> Result<PathBuf, PortError> {
        if !is_session_id(session_id) {
            return Err(PortError::failed(format!(
                "Invalid session id: {session_id}"
            )));
        }
        let root_dir = resolve(&self.options.root_dir);
        let kind = match kind {
            MailboxKind::Read => "read",
            MailboxKind::Unread => "unread",
        };
        let session_dir = resolve(root_dir.join(session_id).join(kind));
        let escapes = match session_dir.strip_prefix(&root_dir) {
            Ok(relative) => relative.as_os_str().is_empty(),
            Err(_) => true,
        };
        if escapes {
            return Err(PortError::failed(format!(
                "Session mailbox path escapes root: {session_id}"
            )));
        }
        Ok(session_dir)
    }
}

impl SessionMailboxPort for NodeSessionMailboxAdapter {
    /// `drainUnread`: at most `limit` (20) unread envelopes, oldest name first, each moved to
    /// `read/` after it was parsed.
    fn drain_unread(
        &self,
        input: DrainUnreadInput,
        cancel: &CancelToken,
    ) -> Result<Vec<SessionMailboxEnvelope>, PortError> {
        let unread_dir = self.session_dir(&input.session_id, MailboxKind::Unread)?;
        let read_dir = self.session_dir(&input.session_id, MailboxKind::Read)?;
        std::fs::create_dir_all(&unread_dir).map_err(fs_error)?;
        std::fs::create_dir_all(&read_dir).map_err(fs_error)?;

        let mut entries: Vec<String> = std::fs::read_dir(&unread_dir)
            .map_err(fs_error)?
            .map(|entry| {
                entry
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .map_err(fs_error)
            })
            .collect::<Result<Vec<_>, _>>()?;
        entries.retain(|entry| entry.ends_with(".json"));
        entries.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        let end = js_slice_end(entries.len(), input.limit.unwrap_or(20));
        entries.truncate(end);

        let mut messages = Vec::new();
        for entry in entries {
            cancel.check().map_err(cancelled)?;
            let unread_path = unread_dir.join(&entry);
            let read_path = read_dir.join(&entry);
            let content = read_utf8(&unread_path)?;
            let envelope = parse_envelope(&content)?;
            messages.push(envelope);
            std::fs::rename(&unread_path, &read_path).map_err(fs_error)?;
        }
        Ok(messages)
    }
}

/// `createNodeSessionMailboxAdapter`.
pub fn create_node_session_mailbox_adapter(
    options: NodeSessionMailboxOptions,
) -> NodeSessionMailboxAdapter {
    NodeSessionMailboxAdapter::new(options)
}

/// `parseEnvelope`: `JSON.parse` and the shape check (version `1`, five strings).
fn parse_envelope(content: &str) -> Result<SessionMailboxEnvelope, PortError> {
    let parsed: Value = serde_json::from_str(content).map_err(|error| PortError::Failed {
        name: "SyntaxError".to_string(),
        message: error.to_string(),
    })?;
    let string = |key: &str| parsed.get(key).and_then(Value::as_str).map(str::to_string);
    let version_is_one = parsed.get("version").and_then(Value::as_f64) == Some(1.0);
    match (
        version_is_one,
        string("messageId"),
        string("fromSessionId"),
        string("toSessionId"),
        string("content"),
        string("createdAt"),
    ) {
        (
            true,
            Some(message_id),
            Some(from_session_id),
            Some(to_session_id),
            Some(content),
            Some(created_at),
        ) => Ok(SessionMailboxEnvelope {
            version: SessionMailboxEnvelopeVersion::V1,
            message_id,
            from_session_id,
            to_session_id,
            content,
            created_at,
        }),
        _ => Err(PortError::failed("Invalid session mailbox envelope")),
    }
}

/// `SESSION_ID_PATTERN`: `^sess_[A-Za-z0-9._-]+$`.
fn is_session_id(value: &str) -> bool {
    value.strip_prefix("sess_").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    })
}

/// The end index of JavaScript's `array.slice(0, limit)`.
fn js_slice_end(len: usize, limit: i64) -> usize {
    let len_i = i64::try_from(len).unwrap_or(i64::MAX);
    let end = if limit < 0 {
        (len_i + limit).max(0)
    } else {
        limit.min(len_i)
    };
    usize::try_from(end).unwrap_or(0)
}

/// `readFile(path, "utf8")`.
fn read_utf8(path: &Path) -> Result<String, PortError> {
    let bytes = std::fs::read(path).map_err(fs_error)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn fs_error(error: std::io::Error) -> PortError {
    PortError::failed(error.to_string())
}

fn cancelled(error: zc_rt::RtError) -> PortError {
    match error {
        zc_rt::RtError::Cancelled(reason) => PortError::Cancelled(reason),
        other => PortError::failed(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = include_str!("../../../../lanes/t20/mailbox_probe.out");

    fn scratch() -> PathBuf {
        std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("it is in a directory")
            .join(format!("mailbox-{}", std::process::id()))
    }

    fn envelope(id: &str) -> String {
        format!(
            "{{\"version\":1,\"messageId\":\"{id}\",\"fromSessionId\":\"sess_from\",\
             \"toSessionId\":\"sess_to\",\"content\":\"hello {id}\",\
             \"createdAt\":\"2026-01-02T03:04:05.000Z\"}}"
        )
    }

    fn put(root: &Path, session: &str, name: &str, content: &str) {
        let dir = root.join(session).join("unread");
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join(name), content).expect("write");
    }

    /// Lists `<root>` recursively, relative, sorted: the state the probe prints.
    fn tree(root: &Path) -> String {
        fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let rel = path
                    .strip_prefix(base)
                    .expect("below the root")
                    .display()
                    .to_string();
                if path.is_dir() {
                    out.push(format!("{rel}/"));
                    walk(base, &path, out);
                } else {
                    out.push(rel);
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out.join(",")
    }

    fn outcome(result: Result<Vec<SessionMailboxEnvelope>, PortError>) -> String {
        match result {
            Ok(messages) => {
                let ids: Vec<&str> = messages.iter().map(|m| m.message_id.as_str()).collect();
                format!("ok {}", ids.join(","))
            }
            Err(PortError::Failed { name, message }) if name == "SyntaxError" => {
                let _ = message;
                "error SyntaxError".to_string()
            }
            Err(PortError::Failed { name, message }) => format!("error {name}: {message}"),
            Err(other) => format!("error {other:?}"),
        }
    }

    #[test]
    fn drains_equal_the_original() {
        let root = scratch();
        let adapter = create_node_session_mailbox_adapter(NodeSessionMailboxOptions {
            root_dir: root.display().to_string(),
        });
        let cancel = CancelToken::new();
        for name in ["003.json", "001.json", "002.json", "010.json", "note.txt"] {
            put(
                &root,
                "sess_a",
                name,
                &envelope(name.trim_end_matches(".json")),
            );
        }
        put(&root, "sess_b", "001.json", "{not json");
        put(&root, "sess_c", "001.json", "{\"version\":2}");
        put(
            &root,
            "sess_d",
            "001.json",
            &envelope("one").replace("\"version\":1", "\"version\":1.0"),
        );
        let calls: [(&str, &str, Option<i64>); 9] = [
            ("first two", "sess_a", Some(2)),
            ("negative limit", "sess_a", Some(-1)),
            ("the rest", "sess_a", None),
            ("empty", "sess_a", None),
            ("new session", "sess_new.x-y_z", None),
            ("bad json", "sess_b", None),
            ("bad envelope", "sess_c", None),
            ("version 1.0", "sess_d", Some(0)),
            ("bad id", "../sess_a", None),
        ];
        let mut lines = Vec::new();
        for (name, session, limit) in calls {
            let result = adapter.drain_unread(
                DrainUnreadInput {
                    session_id: session.to_string(),
                    limit,
                },
                &cancel,
            );
            lines.push(format!("{name}\t{}\t{}", outcome(result), tree(&root)));
        }
        let more = adapter.drain_unread(
            DrainUnreadInput {
                session_id: "sess_d".to_string(),
                limit: None,
            },
            &cancel,
        );
        lines.push(format!(
            "version 1.0 drained\t{}\t{}",
            outcome(more),
            tree(&root)
        ));
        let rows: Vec<&str> = PROBE.lines().collect();
        assert_eq!(lines, rows);
    }

    #[test]
    fn session_ids_and_slices() {
        assert!(is_session_id("sess_A.b-c_9"));
        assert!(!is_session_id("sess_"));
        assert!(!is_session_id("sess_a/b"));
        assert_eq!(js_slice_end(5, -1), 4);
        assert_eq!(js_slice_end(5, -9), 0);
        assert_eq!(js_slice_end(5, 20), 5);
    }
}
