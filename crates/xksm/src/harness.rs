//! The agent-harness logic of XKS-Memory, as `cli/harness.c` of the project does it: every turn
//! of a conversation is stored with its exact time, role and session, embedded with the store's
//! word-vector table, and recalled into later prompts of the same harness.
//!
//! - **Harness:** a named agent program, `[a-z0-9._-]{1,48}`.
//! - **Turn:** one source with the uri `xksm-turn://HARNESS/SESSION/ROLE/TIME_US` and one memory
//!   per chunk; its text starts with the header line `TIME | ROLE | session ID8`.
//! - **Namespaces:** `HARNESS` holds the dialogue (user, assistant, note), `HARNESS-trace` the
//!   tool calls, tool results and thinking. Recall into a prompt searches the dialogue only.
//! - **Place:** the root is `XKSM_HOME`, else `~/XKS-memories`; the index is `XKSM_STORE`, else
//!   `ROOT/.index/agents.xksm`; readable session files are written under `ROOT/HARNESS/` unless
//!   `XKSM_MIRROR=0`.
//!
//! Differences from the command line tool, on purpose: this code never changes the process
//! umask (a program that also writes the user's files must not); it creates the store file
//! with mode 600 and the directories with mode 700 itself. Names longer than the tool's fixed
//! buffers are not cut.

use std::ffi::{CStr, CString, c_char};
use std::fs::{DirBuilder, OpenOptions};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ffi;
use crate::store::{Error, Store};

/// The line that opens a block of recalled turns.
pub const RECALL_HEADER: &str = "XKS-Memory (local store) recalled these earlier turns of this harness related to the prompt; each shows when it happened:\n";

/// Who or what a stored turn is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// A prompt of the user.
    User,
    /// An answer of the model.
    Assistant,
    /// A note stored on request.
    Note,
    /// A tool call.
    ToolUse,
    /// A tool result.
    ToolResult,
    /// Reasoning of the model.
    Thinking,
}

impl Role {
    /// The role as it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Note => "note",
            Role::ToolUse => "tool_use",
            Role::ToolResult => "tool_result",
            Role::Thinking => "thinking",
        }
    }

    fn is_trace(self) -> bool {
        matches!(self, Role::ToolUse | Role::ToolResult | Role::Thinking)
    }
}

/// Where a search looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Scope {
    /// The dialogue of this harness.
    #[default]
    Dialogue,
    /// The dialogue of this harness, then its tool calls, results and thinking.
    All,
    /// Every harness that writes to the store.
    AllHarnesses,
}

impl Scope {
    /// `all-harnesses`, `all`, and anything else as the dialogue.
    pub fn parse(text: &str) -> Scope {
        match text {
            "all-harnesses" => Scope::AllHarnesses,
            "all" => Scope::All,
            _ => Scope::Dialogue,
        }
    }
}

/// A harness name is 1 to 48 of `[a-z0-9._-]`.
pub fn harness_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
}

/// The memory root: `XKSM_HOME`, else `~/XKS-memories`.
pub fn default_root() -> Option<PathBuf> {
    match std::env::var_os("XKSM_HOME").filter(|value| !value.is_empty()) {
        Some(root) => Some(PathBuf::from(root)),
        None => std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(|home| PathBuf::from(home).join("XKS-memories")),
    }
}

/// The index of a root: `XKSM_STORE`, else `ROOT/.index/agents.xksm`.
pub fn default_store(root: &Path) -> PathBuf {
    match std::env::var_os("XKSM_STORE").filter(|value| !value.is_empty()) {
        Some(store) => PathBuf::from(store),
        None => root.join(".index").join("agents.xksm"),
    }
}

/// Exact local time with milliseconds and UTC offset: `2026-11-06T10:35:03.123-06:00`.
pub fn format_time(us: i64) -> String {
    let seconds: libc::time_t = us / 1_000_000;
    let millis = (us / 1000) % 1000;
    // SAFETY: an all-zero `tm` is a valid value of the C structure.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call, which writes only into `tm`.
    unsafe { libc::localtime_r(&seconds, &mut tm) };
    let offset = tm.tm_gmtoff;
    let sign = if offset < 0 { '-' } else { '+' };
    let offset = offset.unsigned_abs();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}{}{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        millis,
        sign,
        offset / 3600,
        (offset % 3600) / 60
    )
}

/// Microseconds since the epoch, now.
pub fn now_us() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_micros()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// One harness on one open store.
pub struct Harness {
    store: Store,
    harness: String,
    c_harness: CString,
    ns: CString,
    ns_trace: CString,
    root: PathBuf,
    c_root: CString,
    store_path: PathBuf,
}

struct MemoryRecord {
    text: Vec<u8>,
    created_us: i64,
    event_us: i64,
    source_id: i64,
}

impl Harness {
    /// Opens the user's store for `harness` (see the module text for the place).
    pub fn open(harness: &str) -> Result<Harness, Error> {
        let root = default_root()
            .ok_or_else(|| Error::invalid("no store path (set XKSM_HOME, XKSM_STORE or HOME)"))?;
        let store_path = default_store(&root);
        Harness::open_at(harness, &root, &store_path)
    }

    /// Opens the store at `store_path` with the session files under `root`.
    pub fn open_at(harness: &str, root: &Path, store_path: &Path) -> Result<Harness, Error> {
        if !harness_name_ok(harness) {
            return Err(Error::invalid(format!(
                "harness name must be 1..48 of [a-z0-9._-]: {harness}"
            )));
        }
        private_directory(root)?;
        if let Some(parent) = store_path.parent() {
            private_directory(parent)?;
        }
        // The store is private to the user. SQLite gives its write-ahead files the mode of the
        // store file, so creating that file with mode 600 is enough.
        OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(store_path)
            .map_err(|error| io_error(store_path, &error))?;
        let store = Store::open(store_path)?;
        Ok(Harness {
            store,
            harness: harness.to_string(),
            c_harness: c_string(harness)?,
            ns: c_string(harness)?,
            ns_trace: c_string(&format!("{harness}-trace"))?,
            root: root.to_path_buf(),
            c_root: CString::new(root.as_os_str().as_bytes())
                .map_err(|_| Error::invalid("the memory root holds a NUL byte"))?,
            store_path: store_path.to_path_buf(),
        })
    }

    /// The harness name.
    pub fn name(&self) -> &str {
        &self.harness
    }

    /// The memory root (session files).
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The index file.
    pub fn store_path(&self) -> &Path {
        &self.store_path
    }

    /// The memories in the whole store, counted now.
    pub fn memory_count(&self) -> i64 {
        self.store.memory_count(None)
    }

    /// The memories of this harness's dialogue, counted now.
    pub fn dialogue_count(&self) -> i64 {
        self.store.memory_count(Some(&self.ns))
    }

    /// Logging is paused: `XKSM_PAUSE` is set to something other than `0`, or the store holds
    /// the pause mark of this harness (`xksm pause HARNESS on`).
    pub fn paused(&self) -> bool {
        if std::env::var_os("XKSM_PAUSE").is_some_and(|value| !value.is_empty() && value != "0") {
            return true;
        }
        self.kv_get(&format!("{}:paused", self.harness)).as_deref() == Some(b"1".as_slice())
    }

    /// Stores one turn (nothing when logging is paused or the text is empty), embeds it, and
    /// after an assistant turn rebuilds the word-vector table when the store has grown enough.
    /// That rebuild can take long on a large store: call this off the interface thread.
    pub fn turn(
        &self,
        role: Role,
        session: &str,
        cwd: Option<&str>,
        text: &str,
        time_us: Option<i64>,
    ) -> Result<(), Error> {
        if self.paused() || text.is_empty() {
            return Ok(());
        }
        let event_us = time_us.unwrap_or_else(now_us);
        let result = self.store_turn(
            role.is_trace(),
            role.as_str(),
            session,
            cwd,
            text.as_bytes(),
            event_us,
        );
        self.maintain(role == Role::Assistant);
        result
    }

    /// The earlier turns of other sessions of this harness that fit `prompt`, as the block a
    /// harness puts in front of the prompt, or `None` when nothing fits. `session` names the
    /// running session, whose turns are already in the conversation. `XKSM_RECALL_K` (4) and
    /// `XKSM_CONTEXT_CHARS` (4000, at most 9500) bound the block.
    pub fn context(&self, prompt: &str, session: Option<&str>) -> Option<String> {
        let k = env_size("XKSM_RECALL_K", 4);
        let cap = env_size("XKSM_CONTEXT_CHARS", 4000).min(9500);
        if k == 0 || prompt.is_empty() {
            return None;
        }
        let mut out = RECALL_HEADER.as_bytes().to_vec();
        let base = out.len();
        let shown = self.recall_text(
            prompt,
            Some(&self.ns),
            session,
            k,
            600,
            base + cap,
            &mut out,
        );
        (shown > 0).then(|| String::from_utf8_lossy(&out).into_owned())
    }

    /// Earlier turns by words and meaning (the `recall` tool). `limit` 0 means 8, at most 50.
    pub fn recall(&self, query: &str, limit: usize, scope: Scope) -> Result<String, String> {
        self.find(true, query, limit, scope)
    }

    /// Earlier turns by exact words, ranked by BM25 (the `search` tool).
    pub fn search(&self, query: &str, limit: usize, scope: Scope) -> Result<String, String> {
        self.find(false, query, limit, scope)
    }

    /// Stores a note with the current time (the `remember` tool).
    pub fn remember(&self, text: &str) -> Result<String, String> {
        if text.is_empty() {
            return Err("text is required".to_string());
        }
        let time = now_us();
        let result = self.store_turn(false, "note", "notes", None, text.as_bytes(), time);
        self.maintain(false);
        match result {
            Ok(()) => Ok(format!("stored at {}", format_time(time))),
            Err(error) => Err(format!("not stored: {}", error.message)),
        }
    }

    /// The recorded sessions of this harness, most recent first (the `sessions` tool). `limit`
    /// 0 means 20.
    pub fn sessions(&self, limit: usize) -> String {
        let mut list: *mut ffi::xksm_session_info = std::ptr::null_mut();
        let mut count = 0usize;
        // SAFETY: the handle is open, the harness name is NUL-terminated, and both out
        // pointers are valid.
        let status = unsafe {
            ffi::xksm_session_list(
                self.store.raw(),
                self.c_harness.as_ptr(),
                if limit > 0 { limit } else { 20 },
                &mut list,
                &mut count,
            )
        };
        let mut out = String::new();
        if status == ffi::XKSM_OK {
            for index in 0..count {
                // SAFETY: the list holds `count` entries.
                let info = unsafe { &*list.add(index) };
                let cwd = c_text(info.cwd);
                out.push_str(&format!(
                    "session {}: {} turns, {} .. {}{}{}\n",
                    c_text(info.id).unwrap_or_default(),
                    info.turns,
                    format_time(info.first_us),
                    format_time(info.last_us),
                    if cwd.is_some() { ", " } else { "" },
                    cwd.unwrap_or_default()
                ));
            }
        }
        // SAFETY: the list and its count are what `xksm_session_list` returned (null and 0
        // after a failure, which the function accepts).
        unsafe { ffi::xksm_session_list_free(list, count) };
        if out.is_empty() {
            out.push_str("no sessions recorded");
        }
        out
    }

    /// The size and state of the store (the `stats` tool).
    pub fn stats(&self) -> String {
        // SAFETY: the handle is open.
        let (built, dim) = unsafe {
            (
                ffi::xksm_semantic_built_memories(self.store.raw()),
                ffi::xksm_semantic_dim(self.store.raw()),
            )
        };
        format!(
            "store {}: {} memories in total; harness {}; word-vector table built from {} memories (dimension {}); logging {}",
            self.store_path.display(),
            self.memory_count(),
            self.harness,
            built,
            dim,
            if self.paused() { "paused" } else { "active" }
        )
    }

    fn find(
        &self,
        by_meaning: bool,
        query: &str,
        limit: usize,
        scope: Scope,
    ) -> Result<String, String> {
        if query.is_empty() {
            return Err("query is required".to_string());
        }
        let limit = if limit > 0 { limit.min(50) } else { 8 };
        // The dialogue namespace, then the trace namespace for `All`: a fused order across two
        // namespaces is not defined, so the dialogue is shown first.
        let first: Option<&CStr> = (scope != Scope::AllHarnesses).then_some(self.ns.as_c_str());
        let second: Option<&CStr> = (scope == Scope::All).then_some(self.ns_trace.as_c_str());
        let mut out = Vec::new();
        let mut shown = 0;
        for (index, ns) in [first, second].into_iter().enumerate() {
            if index == 1 && ns.is_none() {
                break;
            }
            shown += if by_meaning {
                self.recall_text(query, ns, None, limit, 1500, 60_000, &mut out)
            } else {
                self.search_text(query, ns, limit, &mut out)
            };
        }
        if shown == 0 {
            out.extend_from_slice(b"no matching memories");
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// One turn (or trace block) is one source with exact time, role and session; every chunk
    /// carries the time; the first line of the text is the header.
    fn store_turn(
        &self,
        trace: bool,
        role: &str,
        session: &str,
        cwd: Option<&str>,
        text: &[u8],
        event_us: i64,
    ) -> Result<(), Error> {
        if text.is_empty() {
            return Ok(());
        }
        let sid = if session.is_empty() {
            "unknown"
        } else {
            session
        };
        let uri = c_string(&format!(
            "xksm-turn://{}/{}/{}/{}",
            self.harness, sid, role, event_us
        ))?;
        let head = format!(
            "{} | {} | session {}\n",
            format_time(event_us),
            role,
            first_bytes(sid, 8)
        );
        let mut body = Vec::with_capacity(head.len() + text.len());
        body.extend_from_slice(head.as_bytes());
        body.extend_from_slice(text);
        let opts = ffi::xksm_import_opts {
            ns: if trace {
                self.ns_trace.as_ptr()
            } else {
                self.ns.as_ptr()
            },
            category: ffi::XKSM_CAT_EPISODIC,
            format: ffi::XKSM_FMT_TEXT,
            chunk_target: 0,
            event_us,
            header: std::ptr::null(),
        };
        let mut result = ffi::xksm_import_result {
            source_id: 0,
            chunks: 0,
            added: 0,
            duplicates: 0,
        };
        // SAFETY: the handle is open; `uri` and the namespace are NUL-terminated; `body` is
        // valid for `body.len()` bytes; `opts` and `result` live across the call.
        let status = unsafe {
            ffi::xksm_import_buffer(
                self.store.raw(),
                uri.as_ptr(),
                body.as_ptr().cast(),
                body.len(),
                &opts,
                &mut result,
            )
        };
        if status == ffi::XKSM_EXISTS {
            return Ok(());
        }
        if status != ffi::XKSM_OK {
            return Err(self.store.error(status));
        }
        let c_sid = c_string(sid)?;
        let c_cwd = cwd.map(c_string).transpose()?;
        // SAFETY: the handle is open; every string is NUL-terminated or null.
        unsafe {
            ffi::xksm_session_touch(
                self.store.raw(),
                self.c_harness.as_ptr(),
                c_sid.as_ptr(),
                c_cwd.as_ref().map_or(std::ptr::null(), |cwd| cwd.as_ptr()),
                event_us,
            )
        };
        if std::env::var_os("XKSM_MIRROR").is_none_or(|value| value != "0") {
            // The readable session file follows the stored turn; the index stays the authority,
            // so a failure here does not fail the turn.
            // SAFETY: the handle is open and the root is NUL-terminated.
            unsafe {
                ffi::xksm_mirror_turn(self.store.raw(), self.c_root.as_ptr(), result.source_id)
            };
        }
        Ok(())
    }

    /// Embeds what is new, and rebuilds the word-vector table when none exists and the store
    /// holds 200 memories, or when the store has grown 25 % since the last build. A second
    /// process does not start a build while one is running (120 s guard).
    fn maintain(&self, allow_build: bool) {
        let live = self.memory_count();
        // SAFETY: the handle is open.
        let built = unsafe { ffi::xksm_semantic_built_memories(self.store.raw()) };
        let total = usize::try_from(live).unwrap_or(0);
        let mut need =
            allow_build && ((built == 0 && total >= 200) || (built != 0 && total * 4 >= built * 5));
        if need {
            let now = now_us();
            let started = self
                .kv_get("build_started_us")
                .map(|value| leading_integer(&value));
            match started {
                Some(started) if now - started < 120 * 1_000_000 => need = false,
                _ => self.kv_put("build_started_us", now.to_string().as_bytes()),
            }
        }
        if need {
            // SAFETY: an all-zero report is a valid value of the C structure.
            let mut report: ffi::xksm_semantic_report = unsafe { std::mem::zeroed() };
            // SAFETY: the handle is open; null options mean the defaults; the report is valid.
            unsafe { ffi::xksm_semantic_build(self.store.raw(), std::ptr::null(), &mut report) };
            if let Ok(key) = c_string("build_started_us") {
                // SAFETY: the handle is open and the key is NUL-terminated.
                unsafe { ffi::xksm_kv_delete(self.store.raw(), key.as_ptr()) };
            }
        }
        // SAFETY: the handle is open; a null count is accepted.
        unsafe { ffi::xksm_semantic_update(self.store.raw(), std::ptr::null_mut()) };
    }

    /// The parameter list is the one of the C function this follows.
    #[allow(clippy::too_many_arguments)]
    fn recall_text(
        &self,
        query: &str,
        ns: Option<&CStr>,
        exclude_session: Option<&str>,
        k: usize,
        per_hit: usize,
        cap: usize,
        out: &mut Vec<u8>,
    ) -> usize {
        let Ok(query) = c_string(query.split('\0').next().unwrap_or("")) else {
            return 0;
        };
        let opts = ffi::xksm_hybrid_opts {
            ns: ns.map_or(std::ptr::null(), CStr::as_ptr),
            categories: 0,
            match_: 0,
            // Room for hits of the running session, which are skipped.
            limit: k * 3 + 8,
            depth: 0,
            k: 0.0,
            w_lexical: 0.0,
            w_vector: 0.0,
        };
        let mut result = ffi::xksm_hybrid_result {
            hits: std::ptr::null_mut(),
            count: 0,
        };
        // SAFETY: the handle is open; the query and the namespace are NUL-terminated or null;
        // null expansion options mean the defaults; `opts` and `result` live across the call.
        let status = unsafe {
            ffi::xksm_semantic_recall(
                self.store.raw(),
                query.as_ptr(),
                std::ptr::null(),
                &opts,
                &mut result,
            )
        };
        if status != ffi::XKSM_OK {
            return 0;
        }
        let ids: Vec<i64> = (0..result.count)
            // SAFETY: the result holds `count` hits.
            .map(|index| unsafe { (*result.hits.add(index)).id })
            .collect();
        let shown = self.format_hits(&ids, exclude_session, k, per_hit, cap, ns.is_none(), out);
        // SAFETY: the result is what `xksm_semantic_recall` filled.
        unsafe { ffi::xksm_hybrid_free(&mut result) };
        shown
    }

    fn search_text(
        &self,
        query: &str,
        ns: Option<&CStr>,
        limit: usize,
        out: &mut Vec<u8>,
    ) -> usize {
        let Ok(query) = c_string(query.split('\0').next().unwrap_or("")) else {
            return 0;
        };
        let opts = ffi::xksm_search_opts {
            ns: ns.map_or(std::ptr::null(), CStr::as_ptr),
            categories: 0,
            match_: 0,
            limit,
        };
        let mut result = ffi::xksm_search_result {
            hits: std::ptr::null_mut(),
            count: 0,
        };
        // SAFETY: the handle is open; the query and the namespace are NUL-terminated or null;
        // `opts` and `result` live across the call.
        let status =
            unsafe { ffi::xksm_search(self.store.raw(), query.as_ptr(), &opts, &mut result) };
        if status != ffi::XKSM_OK {
            return 0;
        }
        let ids: Vec<i64> = (0..result.count)
            // SAFETY: the result holds `count` hits.
            .map(|index| unsafe { (*result.hits.add(index)).id })
            .collect();
        let shown = self.format_hits(&ids, None, limit, 1500, 60_000, ns.is_none(), out);
        // SAFETY: the result is what `xksm_search` filled.
        unsafe { ffi::xksm_search_free(&mut result) };
        shown
    }

    /// Appends up to `k` hits as lines `[time | harness | role | session | memory id] text`.
    #[allow(clippy::too_many_arguments)]
    fn format_hits(
        &self,
        ids: &[i64],
        exclude_session: Option<&str>,
        k: usize,
        per_hit: usize,
        total_cap: usize,
        show_harness: bool,
        out: &mut Vec<u8>,
    ) -> usize {
        let exclude_session = exclude_session.filter(|session| !session.is_empty());
        let mut shown = 0;
        for &id in ids {
            if shown >= k {
                break;
            }
            let Some(memory) = self.memory(id) else {
                continue;
            };
            let uri = if memory.source_id != 0 {
                self.source_uri(memory.source_id)
            } else {
                String::new()
            };
            let (harness, sid, role) = uri_parts(&uri);
            if exclude_session == Some(sid) {
                continue;
            }
            let time = format_time(if memory.event_us != ffi::XKSM_TIME_NONE {
                memory.event_us
            } else {
                memory.created_us
            });
            let mut body: &[u8] = &memory.text;
            // The header line of a turn is shown as the bracket instead.
            if let Some(newline) = body.iter().position(|byte| *byte == b'\n')
                && find_bytes(body, b" | session ").is_some_and(|tag| tag < newline)
            {
                body = &body[newline + 1..];
            }
            let keep = utf8_cut(body, per_hit);
            let role = if role.is_empty() { "note" } else { role };
            let sid = if sid.is_empty() {
                "-"
            } else {
                first_bytes(sid, 8)
            };
            let head = if show_harness {
                format!(
                    "[{time} | {} | {role} | session {sid} | memory {id}] ",
                    if harness.is_empty() { "-" } else { harness }
                )
            } else {
                format!("[{time} | {role} | session {sid} | memory {id}] ")
            };
            let mut line = head.into_bytes();
            line.extend(body[..keep].iter().map(|byte| match byte {
                b'\n' | b'\r' | b'\t' => b' ',
                other => *other,
            }));
            if keep != body.len() {
                line.extend_from_slice(b" [...]");
            }
            line.push(b'\n');
            if out.len() + line.len() <= total_cap {
                out.extend_from_slice(&line);
                shown += 1;
            }
            if out.len() + 80 > total_cap {
                break;
            }
        }
        shown
    }

    fn memory(&self, id: i64) -> Option<MemoryRecord> {
        // SAFETY: an all-zero record is a valid value of the C structure.
        let mut raw: ffi::xksm_memory = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is open and `raw` is a valid place for the record.
        if unsafe { ffi::xksm_memory_get(self.store.raw(), id, &mut raw) } != ffi::XKSM_OK {
            return None;
        }
        let text = if raw.text.is_null() {
            Vec::new()
        } else {
            // SAFETY: the record's text is valid for `text_len` bytes until it is freed below.
            unsafe { std::slice::from_raw_parts(raw.text.cast::<u8>(), raw.text_len) }.to_vec()
        };
        let record = MemoryRecord {
            text,
            created_us: raw.created_us,
            event_us: raw.event_us,
            source_id: raw.source_id,
        };
        // SAFETY: the record came from `xksm_memory_get` and is not used after this.
        unsafe { ffi::xksm_memory_free(&mut raw) };
        Some(record)
    }

    fn source_uri(&self, source: i64) -> String {
        let mut uri = [0 as c_char; 700];
        // SAFETY: the handle is open; `uri` is valid for its length; a null time is accepted.
        let status = unsafe {
            ffi::xksm_source_info(
                self.store.raw(),
                source,
                uri.as_mut_ptr(),
                uri.len(),
                std::ptr::null_mut(),
            )
        };
        if status != ffi::XKSM_OK {
            return String::new();
        }
        // SAFETY: the buffer started zeroed and the call wrote at most `len - 1` bytes plus NUL.
        unsafe { CStr::from_ptr(uri.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }

    fn kv_get(&self, key: &str) -> Option<Vec<u8>> {
        let key = c_string(key).ok()?;
        let mut value = [0u8; 64];
        let mut len = 0usize;
        // SAFETY: the handle is open; the key is NUL-terminated; `value` is valid for its
        // length.
        let status = unsafe {
            ffi::xksm_kv_get(
                self.store.raw(),
                key.as_ptr(),
                value.as_mut_ptr(),
                value.len(),
                &mut len,
            )
        };
        (status == ffi::XKSM_OK).then(|| value[..len.min(value.len())].to_vec())
    }

    fn kv_put(&self, key: &str, value: &[u8]) {
        if let Ok(key) = c_string(key) {
            // SAFETY: the handle is open; the key is NUL-terminated; `value` is valid for its
            // length.
            unsafe {
                ffi::xksm_kv_put(self.store.raw(), key.as_ptr(), value.as_ptr(), value.len())
            };
        }
    }
}

/// Harness, session and role of `xksm-turn://HARNESS/SESSION/ROLE/TIME`.
fn uri_parts(uri: &str) -> (&str, &str, &str) {
    let Some(rest) = uri.strip_prefix("xksm-turn://") else {
        return ("", "", "");
    };
    let Some((harness, rest)) = rest.split_once('/') else {
        return ("", "", "");
    };
    let Some((sid, rest)) = rest.split_once('/') else {
        return (harness, "", "");
    };
    (harness, sid, rest.split('/').next().unwrap_or(""))
}

/// The longest prefix of at most `max` bytes that ends on a character boundary.
fn utf8_cut(text: &[u8], max: usize) -> usize {
    if text.len() <= max {
        return text.len();
    }
    let mut cut = max;
    while cut > 0 && (text[cut] & 0xC0) == 0x80 {
        cut -= 1;
    }
    cut
}

fn first_bytes(text: &str, max: usize) -> &str {
    let mut cut = text.len().min(max);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    &text[..cut]
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The digits a text starts with, as a number (0 when there are none).
fn leading_integer(text: &[u8]) -> i64 {
    text.iter()
        .take_while(|byte| byte.is_ascii_digit())
        .fold(0i64, |value, byte| {
            value
                .saturating_mul(10)
                .saturating_add(i64::from(byte - b'0'))
        })
}

/// A size from the environment; unset, empty or not a whole number gives the default.
fn env_size(name: &str, default: usize) -> usize {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => value.parse().unwrap_or(default),
        _ => default,
    }
}

fn c_string(text: &str) -> Result<CString, Error> {
    CString::new(text).map_err(|_| Error::invalid("a name holds a NUL byte"))
}

fn c_text(pointer: *const c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    // SAFETY: a non-null string of the core is NUL-terminated and lives until its owner is
    // freed, which happens after this copy.
    Some(
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned(),
    )
}

fn private_directory(path: &Path) -> Result<(), Error> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|error| io_error(path, &error))
}

fn io_error(path: &Path, error: &std::io::Error) -> Error {
    Error {
        status: ffi::XKSM_EIO,
        message: format!("{}: {error}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A fresh scratch directory beside the test executable.
    fn scratch(name: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let dir = exe
            .parent()
            .expect("the test executable lives in a directory")
            .join(format!("xksm-scratch-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch directory");
        dir
    }

    fn open(name: &str) -> Harness {
        // The root does not exist yet, so that opening creates it with its private mode.
        let root = scratch(name).join("root");
        Harness::open_at("polybius", &root, &root.join(".index").join("agents.xksm"))
            .expect("the scratch store opens")
    }

    #[test]
    fn names_times_and_uris_have_their_shapes() {
        assert!(harness_name_ok("polybius") && harness_name_ok("a.b_c-9"));
        assert!(!harness_name_ok("") && !harness_name_ok("Polybius") && !harness_name_ok("a b"));
        assert!(!harness_name_ok(&"a".repeat(49)) && harness_name_ok(&"a".repeat(48)));
        let time = format_time(1_795_000_000_123_456);
        assert_eq!(time.len(), 29, "{time}");
        assert_eq!(&time[10..11], "T");
        assert_eq!(&time[19..23], ".123");
        assert!(matches!(&time[23..24], "+" | "-") && &time[26..27] == ":");
        assert_eq!(
            uri_parts("xksm-turn://omp/abc/assistant/17"),
            ("omp", "abc", "assistant")
        );
        assert_eq!(uri_parts("xksm-turn://omp/abc"), ("omp", "", ""));
        assert_eq!(uri_parts("file:///x"), ("", "", ""));
        assert_eq!(utf8_cut("h\u{e9}llo".as_bytes(), 2), 1);
        assert_eq!(first_bytes("sess-aaaaaaaa1", 8), "sess-aaa");
        assert_eq!(leading_integer(b"120x"), 120);
        assert_eq!(Scope::parse("all"), Scope::All);
        assert_eq!(Scope::parse("anything"), Scope::Dialogue);
    }

    #[test]
    fn turns_are_stored_found_and_recalled_for_another_session() {
        let harness = open("turns");
        assert_eq!(Store::version(), "0.2.0");
        let t = 1_795_000_000_000_000;
        harness
            .turn(
                Role::User,
                "sess-aaaaaaaa1",
                Some("/work"),
                "How do I rotate the lattice codes?",
                Some(t),
            )
            .unwrap();
        harness
            .turn(
                Role::Assistant,
                "sess-aaaaaaaa1",
                Some("/work"),
                "Rotate the lattice codes with the kernel table.",
                Some(t + 1_000_000),
            )
            .unwrap();
        harness
            .turn(
                Role::ToolUse,
                "sess-aaaaaaaa1",
                Some("/work"),
                "Bash: ls lattice",
                Some(t + 2_000_000),
            )
            .unwrap();
        harness
            .turn(
                Role::User,
                "sess-bbbbbbbb2",
                None,
                "Unrelated question about lattice gardening.",
                Some(t + 3_000_000),
            )
            .unwrap();
        assert_eq!(harness.dialogue_count(), 3);
        assert_eq!(harness.memory_count(), 4);

        let found = harness.search("lattice", 0, Scope::Dialogue).unwrap();
        assert_eq!(found.lines().count(), 3, "{found}");
        assert!(
            found.contains(" | user | session sess-aaa | memory "),
            "{found}"
        );
        assert!(
            found.contains("] How do I rotate the lattice codes?\n"),
            "{found}"
        );
        assert!(!found.contains("Bash: ls lattice"));
        let with_trace = harness.search("lattice", 0, Scope::All).unwrap();
        assert!(
            with_trace.contains(" | tool_use | session sess-aaa | memory "),
            "{with_trace}"
        );
        let everywhere = harness
            .recall("lattice codes", 2, Scope::AllHarnesses)
            .unwrap();
        assert!(everywhere.contains(" | polybius | "), "{everywhere}");
        assert_eq!(
            harness.search("", 0, Scope::Dialogue),
            Err("query is required".to_string())
        );
        assert_eq!(
            harness.search("zebra", 0, Scope::Dialogue).unwrap(),
            "no matching memories"
        );

        // The running session is left out of what is recalled for its own prompt.
        let context = harness
            .context("lattice codes", Some("sess-bbbbbbbb2"))
            .unwrap();
        assert!(context.starts_with(RECALL_HEADER));
        assert!(
            context.contains("session sess-aaa") && !context.contains("session sess-bbb"),
            "{context}"
        );
        assert_eq!(harness.context("zebra crossing", None), None);
        assert_eq!(harness.context("", None), None);

        let sessions = harness.sessions(0);
        assert!(
            sessions.contains("session sess-aaaaaaaa1: 3 turns, "),
            "{sessions}"
        );
        assert!(sessions.contains(", /work\n"), "{sessions}");
        let stats = harness.stats();
        assert!(
            stats.contains(": 4 memories in total; harness polybius; ")
                && stats.ends_with("logging active"),
            "{stats}"
        );
    }

    #[test]
    fn notes_are_kept_and_the_store_is_private() {
        let harness = open("notes");
        assert_eq!(harness.remember(""), Err("text is required".to_string()));
        let stored = harness
            .remember("The rack tunnel is on the loopback interface.")
            .unwrap();
        assert!(stored.starts_with("stored at 2"), "{stored}");
        let found = harness.search("tunnel", 0, Scope::Dialogue).unwrap();
        assert!(
            found.contains(" | note | session notes | memory "),
            "{found}"
        );
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(harness.store_path()), 0o600);
        assert_eq!(mode(harness.root()), 0o700);
        assert!(
            harness.root().join("polybius").is_dir(),
            "session files are written"
        );
        assert!(!harness.paused());
    }
}
