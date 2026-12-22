//! The memory of the chat screen: XKS-Memory, built in through the `xksm` crate.
//!
//! Every turn of a conversation goes into the user's XKS-Memory store under the harness name
//! `polybius`; earlier turns of other sessions that fit a new prompt are recalled for the model;
//! the model gets the five memory tools of XKS-Memory (recall, search, remember, sessions,
//! stats); the user reaches the same through the `/memory` command.
//!
//! One thread owns the store, because its handle is used by one thread at a time; everything
//! else sends it jobs. Storing a turn can take long (after an answer the word-vector table may
//! be rebuilt), so `record` never waits. `context` and the tools wait for their answer with a
//! limit; call them from a turn's worker thread, not from the thread that draws the screen.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use serde_json::{Map, Value, json};
use xksm::harness::{Harness, Scope, now_us};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionSpec, ToolResultBudget,
    ToolResultBudgetPreview, ToolResultBudgetStrategy, ToolResultPreviewDirection,
    ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy, ToolTraceRecording, True,
};
use zc_core::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

pub use xksm::harness::Role;

/// The harness name the screen's turns are stored under.
pub const HARNESS: &str = "polybius";

/// How long a prompt waits for its recalled turns (measured cost of a recall on a store of
/// 150,951 memories: 0.14 s).
const CONTEXT_WAIT: Duration = Duration::from_secs(3);
/// How long a memory tool waits for its answer.
const TOOL_WAIT: Duration = Duration::from_secs(30);
/// A tool result or a thought stored as trace is cut to this many bytes, like the transcript
/// import of XKS-Memory does.
const TRACE_MAX: usize = 65_536;

enum Job {
    Turn {
        role: Role,
        session: String,
        cwd: String,
        text: String,
        time_us: i64,
    },
    Context {
        prompt: String,
        session: String,
        cwd: String,
        reply: Sender<Option<String>>,
    },
    Find {
        by_meaning: bool,
        query: String,
        limit: usize,
        scope: Scope,
        reply: Sender<Result<String, String>>,
    },
    Remember {
        text: String,
        reply: Sender<Result<String, String>>,
    },
    Sessions {
        limit: usize,
        reply: Sender<String>,
    },
    Stats {
        reply: Sender<String>,
    },
    Flush {
        reply: Sender<()>,
    },
}

enum State {
    Off {
        reason: String,
    },
    On {
        jobs: Sender<Job>,
        /// What the user is told once at start (an old store left untouched beside this one).
        notice: Option<String>,
        store: String,
        memories: AtomicI64,
    },
}

/// What the screen shows about its memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryState {
    /// Turns are stored and recalled.
    On {
        /// The store directory.
        store: String,
        /// The memories in the whole store, as last counted.
        memories: i64,
    },
    /// There is no memory in this run.
    Off {
        /// Why.
        reason: String,
    },
}

/// The memory of a running screen. Cheap to clone; every clone talks to the same store.
#[derive(Clone)]
pub struct Memory {
    state: Arc<State>,
}

impl Memory {
    /// No memory, for the stated reason (a start option, a test).
    pub fn off(reason: &str) -> Memory {
        Memory {
            state: Arc::new(State::Off {
                reason: reason.to_string(),
            }),
        }
    }

    /// The user's XKS-Memory store (`XKSM_HOME`, else `~/XKS-memories`). A store that cannot be
    /// opened gives a memory that is off and says why; the screen works without it.
    pub fn start() -> Memory {
        Memory::run(Harness::open(HARNESS))
    }

    /// A store at a given place (tests, and a start option for another store).
    pub fn start_at(root: &Path, store: &Path) -> Memory {
        Memory::run(Harness::open_at(HARNESS, root, store))
    }

    fn run(opened: Result<Harness, xksm::store::Error>) -> Memory {
        let harness = match opened {
            Ok(harness) => harness,
            Err(error) => return Memory::off(&error.message),
        };
        let notice = harness.legacy_notice();
        let (jobs, inbox) = channel::<Job>();
        let state = Arc::new(State::On {
            jobs,
            store: harness.store_path().display().to_string(),
            notice,
            memories: AtomicI64::new(harness.memory_count()),
        });
        let counter = Arc::clone(&state);
        drop(zc_rt::registry::spawn("polybius-memory", move || {
            for job in inbox {
                match job {
                    Job::Turn {
                        role,
                        session,
                        cwd,
                        text,
                        time_us,
                    } => {
                        // A turn that cannot be stored must not disturb the conversation; the
                        // next `stats` shows a store that stopped growing.
                        let _ = harness.turn(role, &session, Some(&cwd), &text, Some(time_us));
                        if let State::On { memories, .. } = &*counter {
                            memories.store(harness.memory_count(), Ordering::Relaxed);
                        }
                    }
                    Job::Context {
                        prompt,
                        session,
                        cwd,
                        reply,
                    } => drop(reply.send(harness.context_in(&prompt, Some(&session), Some(&cwd)))),
                    Job::Find {
                        by_meaning,
                        query,
                        limit,
                        scope,
                        reply,
                    } => drop(reply.send(if by_meaning {
                        harness.recall(&query, limit, scope)
                    } else {
                        harness.search(&query, limit, scope)
                    })),
                    Job::Remember { text, reply } => drop(reply.send(harness.remember(&text))),
                    Job::Sessions { limit, reply } => drop(reply.send(harness.sessions(limit))),
                    Job::Stats { reply } => drop(reply.send(harness.stats())),
                    Job::Flush { reply } => drop(reply.send(())),
                }
            }
        }));
        Memory { state }
    }

    /// Whether turns are stored and recalled.
    pub fn is_on(&self) -> bool {
        matches!(&*self.state, State::On { .. })
    }

    /// What the screen shows about its memory.
    pub fn state(&self) -> MemoryState {
        match &*self.state {
            State::Off { reason } => MemoryState::Off {
                reason: reason.clone(),
            },
            State::On {
                store, memories, ..
            } => MemoryState::On {
                store: store.clone(),
                memories: memories.load(Ordering::Relaxed),
            },
        }
    }

    /// One row for the sidebar: `on, 150,951 memories` or `off: <reason>`.
    pub fn status_line(&self) -> String {
        match self.state() {
            MemoryState::On { memories, .. } => format!("on, {} memories", thousands(memories)),
            MemoryState::Off { reason } => format!("off: {reason}"),
        }
    }

    /// What the user is told once when the memory starts: an older XKS-Memory store (SQLite,
    /// before version 1.0.0) lies beside the store in use; it is left untouched and not read.
    pub fn notice(&self) -> Option<String> {
        match &*self.state {
            State::On { notice, .. } => notice.clone(),
            State::Off { .. } => None,
        }
    }

    /// Stores one turn, with the time of this call. Never waits. `Role::User` and
    /// `Role::Assistant` are the dialogue; `Role::ToolUse`, `Role::ToolResult` and
    /// `Role::Thinking` are the trace (searched only on request) and are cut to 65,536 bytes.
    pub fn record(&self, role: Role, session: &str, cwd: &str, text: &str) {
        let State::On { jobs, .. } = &*self.state else {
            return;
        };
        let text = match role {
            Role::ToolUse | Role::ToolResult | Role::Thinking if text.len() > TRACE_MAX => {
                let mut cut = TRACE_MAX;
                while !text.is_char_boundary(cut) {
                    cut -= 1;
                }
                format!(
                    "{}\n[cut at {TRACE_MAX} bytes of {}]",
                    &text[..cut],
                    text.len()
                )
            }
            _ => text.to_string(),
        };
        let _ = jobs.send(Job::Turn {
            role,
            session: session.to_string(),
            cwd: cwd.to_string(),
            text,
            time_us: now_us(),
        });
    }

    /// The earlier turns of other sessions that fit `prompt`, as the block XKS-Memory hands to
    /// a harness, or `None` (nothing fits, memory off, or no answer within 3 s). `cwd` is the
    /// session's directory: turns of sessions in the same project rank first.
    pub fn context(&self, prompt: &str, session: &str, cwd: &str) -> Option<String> {
        let State::On { jobs, .. } = &*self.state else {
            return None;
        };
        let (reply, answer) = channel();
        jobs.send(Job::Context {
            prompt: prompt.to_string(),
            session: session.to_string(),
            cwd: cwd.to_string(),
            reply,
        })
        .ok()?;
        answer.recv_timeout(CONTEXT_WAIT).ok().flatten()
    }

    /// A recalled block as the model is given it.
    pub fn reminder(block: &str) -> String {
        format!("<system-reminder>\n{block}</system-reminder>")
    }

    /// Waits until everything sent so far is done (before the screen exits, and in tests).
    pub fn flush(&self) {
        if let State::On { jobs, .. } = &*self.state {
            let (reply, answer) = channel();
            if jobs.send(Job::Flush { reply }).is_ok() {
                let _ = answer.recv_timeout(Duration::from_secs(120));
            }
        }
    }

    /// The `/memory` command: no words or `stats` shows the store; `sessions` lists the recorded
    /// sessions; `search WORDS` finds exact words; `all WORDS` recalls across every harness of
    /// the store; `remember TEXT` stores a note; anything else is recalled by words and meaning.
    pub fn command(&self, args: &str) -> String {
        if let State::Off { reason } = &*self.state {
            return format!("memory is off: {reason}");
        }
        let args = args.trim();
        let (word, rest) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
        let rest = rest.trim();
        let answer = match word {
            "" | "stats" => self.ask(|reply| Job::Stats { reply }).map(Ok),
            "sessions" => self.ask(|reply| Job::Sessions { limit: 20, reply }).map(Ok),
            "remember" => self.ask(|reply| Job::Remember {
                text: rest.to_string(),
                reply,
            }),
            "search" => self.find(false, rest, 8, Scope::Dialogue),
            "all" => self.find(true, rest, 8, Scope::AllHarnesses),
            _ => self.find(true, args, 8, Scope::Dialogue),
        };
        match answer {
            Some(Ok(text)) | Some(Err(text)) => text,
            None => "the memory did not answer in time".to_string(),
        }
    }

    fn find(
        &self,
        by_meaning: bool,
        query: &str,
        limit: usize,
        scope: Scope,
    ) -> Option<Result<String, String>> {
        self.ask(|reply| Job::Find {
            by_meaning,
            query: query.to_string(),
            limit,
            scope,
            reply,
        })
    }

    fn ask<T>(&self, job: impl FnOnce(Sender<T>) -> Job) -> Option<T> {
        let State::On { jobs, .. } = &*self.state else {
            return None;
        };
        let (reply, answer) = channel();
        jobs.send(job(reply)).ok()?;
        answer.recv_timeout(TOOL_WAIT).ok()
    }

    /// The memory tools offered to the model: the five tools of XKS-Memory with its own
    /// descriptions and parameters. None when the memory is off.
    pub fn entries(&self) -> Vec<ToolEntry> {
        if !self.is_on() {
            return Vec::new();
        }
        let scope_schema = json!({"type": "string", "enum": ["dialogue", "all", "all-harnesses"]});
        let find = |by_meaning: bool| {
            let memory = self.clone();
            move |input: &Value| -> Option<Result<String, String>> {
                memory.find(
                    by_meaning,
                    input.get("query").and_then(Value::as_str).unwrap_or(""),
                    limit_of(input),
                    Scope::parse(input.get("scope").and_then(Value::as_str).unwrap_or("")),
                )
            }
        };
        let remember = self.clone();
        let sessions = self.clone();
        let stats = self.clone();
        vec![
            entry(
                "MemoryRecall",
                "Recall earlier turns of this agent harness from the local XKS-Memory store by meaning and words (hybrid BM25 + word-vector search). Each result shows when it happened (local time with UTC offset), the role, the session and the text. scope: 'dialogue' (default) = prompts, replies, notes; 'all' = also tool calls, tool results and thinking; 'all-harnesses' = every harness and imported document.",
                json!({"type": "object", "properties": {"query": {"type": "string", "description": "What to recall"}, "limit": {"type": "integer", "description": "Results, default 8, at most 50"}, "scope": scope_schema}, "required": ["query"]}),
                true,
                find(true),
            ),
            entry(
                "MemorySearch",
                "Exact word search (BM25) over the local XKS-Memory store, for names, identifiers, error strings and dates such as 2026-11-05. Same scopes as recall.",
                json!({"type": "object", "properties": {"query": {"type": "string"}, "limit": {"type": "integer"}, "scope": scope_schema}, "required": ["query"]}),
                true,
                find(false),
            ),
            entry(
                "MemoryRemember",
                "Store a note in the local XKS-Memory store with the current time, for later recall.",
                json!({"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}),
                false,
                move |input: &Value| {
                    let text = input.get("text").and_then(Value::as_str).unwrap_or("");
                    remember.ask(|reply| Job::Remember {
                        text: text.to_string(),
                        reply,
                    })
                },
            ),
            entry(
                "MemorySessions",
                "List the recorded sessions of this harness, most recent first, with turn counts and time ranges.",
                json!({"type": "object", "properties": {"limit": {"type": "integer"}}}),
                true,
                move |input: &Value| {
                    sessions
                        .ask(|reply| Job::Sessions {
                            limit: limit_of(input),
                            reply,
                        })
                        .map(Ok)
                },
            ),
            entry(
                "MemoryStats",
                "Size and state of the local XKS-Memory store.",
                json!({"type": "object", "properties": {}}),
                true,
                move |_input: &Value| stats.ask(|reply| Job::Stats { reply }).map(Ok),
            ),
        ]
    }
}

fn limit_of(input: &Value) -> usize {
    input
        .get("limit")
        .and_then(Value::as_i64)
        .and_then(|limit| usize::try_from(limit).ok())
        .unwrap_or(0)
}

fn thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if value < 0 { format!("-{out}") } else { out }
}

fn failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// One memory tool. The four that only read run without a question. `MemoryRemember` writes
/// only into the user's own memory store: it is declared as a low-risk tool whose effect stays
/// with the session's own state, which the original's default mode runs without a question,
/// as it does for its own memory writes.
fn entry(
    name: &str,
    description: &str,
    input_schema: Value,
    read_only: bool,
    run: impl Fn(&Value) -> Option<Result<String, String>> + Send + Sync + 'static,
) -> ToolEntry {
    let side_effect_scope = if read_only {
        ToolSideEffectScope::None
    } else {
        ToolSideEffectScope::Session
    };
    let mut output_schema = Map::new();
    output_schema.insert("type".to_string(), Value::from("string"));
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Search and extend the local XKS-Memory store of earlier turns".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: input_schema.as_object().cloned().unwrap_or_default(),
            output_schema,
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "memory".to_string(),
                reason: "The memory tools read the local XKS-Memory store; MemoryRemember adds a note to it"
                    .to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope,
                needs_approval: false,
                pattern_sources: Vec::new(),
                always_allow_pattern_sources: None,
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: 60_000,
                max_model_bytes: 60_000,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(60_000),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: 30_000,
                    max_ms: None,
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: false,
                cleanup: ToolCancellationCleanup::BestEffort,
                user_visible_message: format!("{name} was cancelled"),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: false,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: None,
            always_load: None,
            search_hint: None,
            name: name.to_string(),
            description: Some(description.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: Some(true),
            read_only,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(30_000),
            max_output_bytes: Some(60_000),
            side_effect_scope,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(move |input: &Value, _context: &ToolExecutionContext| {
            match run(input) {
                Some(Ok(text)) => Ok(Value::String(text)),
                Some(Err(message)) => Err(failed(&message)),
                None => Err(failed("the memory did not answer in time")),
            }
        }),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: None,
        resolve_timeout_budget_ms: None,
        runtime_input_schema: None,
        runtime_output_schema: None,
        retain_execution: None,
        model_content_protection: None,
        result_artifact_content_type: None,
        permission_capability_group: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_persisted_model_content: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use zc_rt::CancelToken;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        exe.parent()
            .expect("the test executable lives in a directory")
            .join(format!("memory-scratch-{}-{name}", std::process::id()))
            .join("root")
    }

    fn memory(name: &str) -> Memory {
        let root = scratch(name);
        let memory = Memory::start_at(&root, &root.join(".index").join(xksm::harness::STORE));
        assert!(memory.is_on(), "{:?}", memory.state());
        memory
    }

    fn call(memory: &Memory, name: &str, input: Value) -> Result<String, String> {
        let entries = memory.entries();
        let entry = entries
            .iter()
            .find(|entry| entry.metadata.name == name)
            .expect("the tool is offered");
        let context = ToolExecutionContext::new("call", "session", "/", "/", CancelToken::new());
        match (entry.handler)(&input, &context) {
            Ok(Value::String(text)) => Ok(text),
            Ok(other) => panic!("a memory tool answers with text, not {other}"),
            Err(error) => Err(error.message.clone()),
        }
    }

    #[test]
    fn turns_are_stored_and_recalled_for_a_later_session() {
        let memory = memory("turns");
        memory.record(
            Role::User,
            "sess-aaaaaaaa1",
            "/work",
            "How is the lattice code of a vector rotated?",
        );
        memory.record(
            Role::Assistant,
            "sess-aaaaaaaa1",
            "/work",
            "The kernel table rotates the lattice code.",
        );
        memory.record(
            Role::ToolResult,
            "sess-aaaaaaaa1",
            "/work",
            &"x".repeat(TRACE_MAX + 10),
        );
        memory.flush();
        assert!(
            memory.status_line().starts_with("on, "),
            "{}",
            memory.status_line()
        );
        // A trace longer than the limit is stored cut, with a note that names both sizes.
        let trace = call(
            &memory,
            "MemorySearch",
            json!({"query": "65546", "scope": "all"}),
        )
        .unwrap();
        assert!(
            trace.contains("| tool_result | session sess-aaa |"),
            "{trace}"
        );

        let block = memory
            .context("lattice code rotation", "sess-bbbbbbbb2", "/work")
            .expect("something is recalled");
        assert!(block.starts_with(xksm::harness::RECALL_HEADER), "{block}");
        assert!(
            block.contains("| user | session sess-aaa |")
                && block.contains("The kernel table rotates"),
            "{block}"
        );
        assert_eq!(
            memory.context("lattice code rotation", "sess-aaaaaaaa1", "/work"),
            None,
            "the running session is left out"
        );
        assert!(
            Memory::reminder(&block).starts_with(
                "<system-reminder>\n<xks-memory-reference type=\"historical-data-only\""
            )
        );

        let said = memory.command("search kernel");
        assert!(said.contains("| assistant | session sess-aaa |"), "{said}");
        assert!(memory.command("").contains("harness polybius"));
        assert!(
            memory
                .command("sessions")
                .starts_with("session sess-aaaaaaaa1: 3 turns, ")
        );
        assert_eq!(memory.command("search"), "query is required");
    }

    #[test]
    fn the_model_gets_the_five_memory_tools() {
        let memory = memory("tools");
        let names: Vec<String> = memory
            .entries()
            .iter()
            .map(|entry| entry.metadata.name.clone())
            .collect();
        assert_eq!(
            names,
            [
                "MemoryRecall",
                "MemorySearch",
                "MemoryRemember",
                "MemorySessions",
                "MemoryStats"
            ]
        );
        let stored = call(
            &memory,
            "MemoryRemember",
            json!({"text": "The tunnel is on the loopback interface."}),
        )
        .unwrap();
        assert!(stored.starts_with("stored at 2"), "{stored}");
        let found = call(&memory, "MemorySearch", json!({"query": "tunnel"})).unwrap();
        assert!(
            found.contains("| note | session notes |") && found.contains("loopback"),
            "{found}"
        );
        let recalled = call(
            &memory,
            "MemoryRecall",
            json!({"query": "loopback tunnel", "limit": 3, "scope": "all-harnesses"}),
        )
        .unwrap();
        assert!(recalled.contains("| polybius | note |"), "{recalled}");
        assert_eq!(
            call(&memory, "MemoryRecall", json!({})),
            Err("query is required".to_string())
        );
        assert_eq!(
            call(&memory, "MemoryRemember", json!({"text": ""})),
            Err("text is required".to_string())
        );
        assert!(
            call(&memory, "MemorySessions", json!({}))
                .unwrap()
                .starts_with("session notes: 1 turns, ")
        );
        assert!(
            call(&memory, "MemoryStats", json!({}))
                .unwrap()
                .contains("logging active")
        );
        // Only the note taker changes anything, and none of them asks.
        for entry in memory.entries() {
            assert_eq!(
                entry.metadata.read_only,
                entry.metadata.name != "MemoryRemember"
            );
            assert!(!entry.metadata.needs_approval && !entry.metadata.destructive);
        }
    }

    #[test]
    fn an_older_store_beside_the_new_one_is_left_alone_and_reported() {
        let root = scratch("legacy");
        let old = root.join(".index").join(xksm::harness::LEGACY_STORE);
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        let mut bytes = b"SQLite format 3\0".to_vec();
        bytes.resize(1024, 1);
        std::fs::write(&old, &bytes).unwrap();
        let started = Memory::start_at(&root, &root.join(".index").join(xksm::harness::STORE));
        assert!(started.is_on(), "{:?}", started.state());
        let notice = started.notice().expect("the older store is reported");
        assert!(notice.contains("left untouched"), "{notice}");
        started.record(Role::User, "s", "/work", "A turn in the new store.");
        started.flush();
        assert_eq!(std::fs::read(&old).unwrap(), bytes);
        assert_eq!(memory("fresh").notice(), None);
    }

    #[test]
    fn a_memory_that_is_off_does_nothing_and_says_why() {
        let memory = Memory::off("turned off at start");
        assert!(!memory.is_on());
        assert_eq!(memory.status_line(), "off: turned off at start");
        memory.record(Role::User, "s", "/", "text");
        memory.flush();
        assert_eq!(memory.context("text", "t", "/"), None);
        assert!(memory.entries().is_empty());
        assert_eq!(
            memory.command("anything"),
            "memory is off: turned off at start"
        );
        assert_eq!(thousands(150_951), "150,951");
        assert_eq!(thousands(7), "7");
    }
}
