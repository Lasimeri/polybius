//! Port of `apps/zcode-cli/packages/core/src/memory/dream.ts` (239 lines): the timing, the lock
//! and the prompt of the memory consolidation ("dream") agent, and the paths it touched.
//!
//! Deviations from one to one:
//! - The file system calls are synchronous `std::fs` calls; a rejected call is a
//!   `RuntimeError` with the operating system's message.
//! - Times are integer epoch milliseconds (`i64`): `stat().mtimeMs` is floored to the
//!   millisecond and the restored modification time is that millisecond.
//! - `process.kill(pid, 0)` is the existence of `/proc/<pid>` (no `unsafe` outside the
//!   foundation crates; the precedent of `zc-adapters/src/storage/workspace_hook_trust_store.rs`).
//!   A process of another user therefore counts as live, where the original's `EPERM` counts
//!   it as dead.
//! - The prompt is the original's template literal emitted by `lanes/t8/scratch/tpl2rs.c`
//!   (ASCII only: its em and en dashes are `\u{2014}` and `\u{2013}` escapes).

use std::collections::HashSet;
use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use zc_contracts::model::index::ModelToolCall;

use crate::memory::memory_file_path::{
    ResolveContainedMemoryFilePathInput, resolve_contained_memory_file_path,
};
use crate::runtime::types::RuntimeError;
use crate::tool::handlers::bash_command_parser::analyze_bash_command;
use crate::tool::path_normalization::posix_normalize;

const DREAM_LOCK_FILE: &str = ".consolidate-lock";
const DREAM_LOCK_FRESH_MS: i64 = 60 * 60 * 1000;
const AUTO_DREAM_MINIMUM_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;
const AUTO_DREAM_SCAN_THROTTLE_MS: i64 = 10 * 60 * 1000;

/// The `reason` of a skipped `AutoDreamTimingDecision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutoDreamSkipReason {
    /// `minimum-interval`.
    MinimumInterval,
    /// `scan-throttled`.
    ScanThrottled,
}

impl AutoDreamSkipReason {
    /// The wire text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MinimumInterval => "minimum-interval",
            Self::ScanThrottled => "scan-throttled",
        }
    }
}

/// `AutoDreamTimingDecision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoDreamTimingDecision {
    /// `{ decision: "scan" }`.
    Scan,
    /// `{ decision: "skip", reason }`.
    Skip {
        /// `reason`.
        reason: AutoDreamSkipReason,
    },
}

/// The `input` of `evaluateAutoDreamTiming`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvaluateAutoDreamTimingInput {
    /// `lastConsolidatedAtMs`.
    pub last_consolidated_at_ms: i64,
    /// `lastScanAtMs`.
    pub last_scan_at_ms: i64,
    /// `nowMs`.
    pub now_ms: i64,
}

/// `evaluateAutoDreamTiming(input)`.
pub fn evaluate_auto_dream_timing(input: EvaluateAutoDreamTimingInput) -> AutoDreamTimingDecision {
    if input.now_ms - input.last_consolidated_at_ms < AUTO_DREAM_MINIMUM_INTERVAL_MS {
        return AutoDreamTimingDecision::Skip {
            reason: AutoDreamSkipReason::MinimumInterval,
        };
    }
    if input.now_ms - input.last_scan_at_ms < AUTO_DREAM_SCAN_THROTTLE_MS {
        return AutoDreamTimingDecision::Skip {
            reason: AutoDreamSkipReason::ScanThrottled,
        };
    }
    AutoDreamTimingDecision::Scan
}

/// `stat(path).mtimeMs`, floored to the millisecond.
fn mtime_ms(path: &str) -> std::io::Result<i64> {
    let modified = fs::metadata(path)?.modified()?;
    Ok(match modified.duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_millis() as i64,
        Err(before) => -(before.duration().as_millis() as i64),
    })
}

fn io_error(error: std::io::Error) -> RuntimeError {
    RuntimeError::new(error.to_string())
}

/// `readDreamLastConsolidatedAt(memoryRoot)`: the lock file's modification time, 0 without it.
pub fn read_dream_last_consolidated_at(memory_root: &str) -> i64 {
    mtime_ms(&dream_lock_path(memory_root)).unwrap_or(0)
}

/// The `input` of `acquireDreamLock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcquireDreamLockInput<'a> {
    /// `memoryRoot`.
    pub memory_root: &'a str,
    /// `nowMs` (absent: the system clock).
    pub now_ms: Option<i64>,
    /// `pid` (absent: this process).
    pub pid: Option<i64>,
}

/// `Number.parseInt(text.trim(), 10)` when it is a finite number.
fn parse_pid(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let (sign, digits) = match trimmed.as_bytes().first() {
        Some(b'-') => (-1, &trimmed[1..]),
        Some(b'+') => (1, &trimmed[1..]),
        _ => (1, trimmed),
    };
    let end = digits
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end].parse::<i64>().ok().map(|value| sign * value)
}

/// `acquireDreamLock(input)`: the prior modification time (0 when there was no lock) when this
/// process now owns the lock, `None` when a live owner holds a fresh lock or the readback lost.
pub fn acquire_dream_lock(input: AcquireDreamLockInput<'_>) -> Result<Option<i64>, RuntimeError> {
    let lock_path = dream_lock_path(input.memory_root);
    let now_ms = input.now_ms.unwrap_or_else(now_epoch_ms);
    let pid = input.pid.unwrap_or_else(|| i64::from(std::process::id()));
    let mut prior_mtime_ms: Option<i64> = None;
    let mut prior_pid: Option<i64> = None;

    // Missing or unreadable both count as no owner; the write-readback below decides ownership.
    if let (Ok(lock_mtime_ms), Ok(content)) = (mtime_ms(&lock_path), fs::read_to_string(&lock_path))
    {
        prior_mtime_ms = Some(lock_mtime_ms);
        if let Some(parsed_pid) = parse_pid(&content) {
            prior_pid = Some(parsed_pid);
        }
    }

    if let (Some(prior_mtime_ms), Some(prior_pid)) = (prior_mtime_ms, prior_pid)
        && now_ms - prior_mtime_ms < DREAM_LOCK_FRESH_MS
        && is_live_process(prior_pid)
    {
        return Ok(None);
    }

    fs::create_dir_all(input.memory_root).map_err(io_error)?;
    fs::write(&lock_path, pid.to_string()).map_err(io_error)?;
    let Ok(written) = fs::read_to_string(&lock_path) else {
        return Ok(None);
    };
    if parse_pid(&written) != Some(pid) {
        return Ok(None);
    }
    Ok(Some(prior_mtime_ms.unwrap_or(0)))
}

/// The `input` of `restoreDreamLockAfterFailure`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreDreamLockAfterFailureInput<'a> {
    /// `memoryRoot`.
    pub memory_root: &'a str,
    /// `priorMtimeMs`.
    pub prior_mtime_ms: i64,
}

/// `restoreDreamLockAfterFailure(input)`: removes a lock that did not exist before, otherwise
/// empties it and puts its prior modification time back.
pub fn restore_dream_lock_after_failure(
    input: RestoreDreamLockAfterFailureInput<'_>,
) -> Result<(), RuntimeError> {
    let lock_path = dream_lock_path(input.memory_root);
    if input.prior_mtime_ms == 0 {
        fs::remove_file(&lock_path).map_err(io_error)?;
        return Ok(());
    }
    fs::write(&lock_path, "").map_err(io_error)?;
    let prior = if input.prior_mtime_ms >= 0 {
        UNIX_EPOCH + Duration::from_millis(input.prior_mtime_ms as u64)
    } else {
        UNIX_EPOCH - Duration::from_millis(input.prior_mtime_ms.unsigned_abs())
    };
    let file = fs::OpenOptions::new()
        .write(true)
        .open(&lock_path)
        .map_err(io_error)?;
    file.set_times(fs::FileTimes::new().set_accessed(prior).set_modified(prior))
        .map_err(io_error)?;
    Ok(())
}

/// The `input` of `buildMemoryDreamPrompt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildMemoryDreamPromptInput<'a> {
    /// `memoryRoot`.
    pub memory_root: &'a str,
    /// `sessionIds`.
    pub session_ids: &'a [String],
    /// `transcriptRoot`.
    pub transcript_root: &'a str,
}

/// `buildMemoryDreamPrompt(input)`.
pub fn build_memory_dream_prompt(input: BuildMemoryDreamPromptInput<'_>) -> String {
    let session_lines = input
        .session_ids
        .iter()
        .map(|session_id| format!("- {session_id}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        concat!(
            "# Dream: Memory Consolidation\n",
            "\n",
            "You are performing a dream \u{2014} a reflective pass over your memory files. Synthesize what you've learned recently into durable, well-organized memories so that future sessions can orient quickly.\n",
            "\n",
            "Memory directory: `{memory_root}/`\n",
            "This directory already exists \u{2014} write to it directly with the Write tool (do not run mkdir or check for its existence).\n",
            "\n",
            "Session transcripts: `{transcript_root}` (large JSONL files \u{2014} grep narrowly, don't read whole files)\n",
            "\n",
            "---\n",
            "\n",
            "## Phase 1 \u{2014} Orient\n",
            "\n",
            "- `ls` the memory directory to see what already exists\n",
            "- Read `MEMORY.md` to understand the current index\n",
            "- Skim existing topic files so you improve them rather than creating duplicates\n",
            "- `ls -R logs/` \u{2014} recent activity logs (one file per session under `YYYY/MM/DD/`). If a `sessions/` subdirectory also exists, review recent entries there too\n",
            "\n",
            "## Phase 2 \u{2014} Gather recent signal\n",
            "\n",
            "Look for new information worth persisting. Sources in rough priority order:\n",
            "\n",
            "1. **Session logs** (`logs/YYYY/MM/DD/<id>-<title>.md`) \u{2014} the append-only activity stream, one file per session. Read the most recent 1\u{2013}3 days of sessions (the filename title tells you what each was about); each line is prefix-coded (`>` user, `<` assistant, `.` tool call)\n",
            "2. **Existing memories that drifted** \u{2014} facts that contradict something you see in the codebase now\n",
            "3. **Transcript search** \u{2014} if you need specific context (e.g., \"what was the error message from yesterday's build failure?\"), grep the JSONL transcripts for narrow terms:\n",
            "   `grep -rn \"<narrow term>\" {transcript_root}/ --include=\"*.jsonl\" | tail -50`\n",
            "\n",
            "Don't exhaustively read transcripts. Look only for things you already suspect matter.\n",
            "\n",
            "## Phase 3 \u{2014} Consolidate\n",
            "\n",
            "For each thing worth remembering, write or update a memory file at the top level of the memory directory. Use the memory file format and type conventions from your system prompt's auto-memory section \u{2014} it's the source of truth for what to save, how to structure it, and what NOT to save.\n",
            "\n",
            "Focus on:\n",
            "- Merging new signal into existing topic files rather than creating near-duplicates\n",
            "- Converting relative dates (\"yesterday\", \"last week\") to absolute dates so they remain interpretable after time passes\n",
            "- Deleting contradicted facts \u{2014} if today's investigation disproves an old memory, fix it at the source\n",
            "\n",
            "## Phase 4 \u{2014} Prune and index\n",
            "\n",
            "Update `MEMORY.md` so it stays under 200 lines AND under ~25KB. It's an **index**, not a dump \u{2014} each entry should be one line under ~150 characters: `- [Title](file.md) \u{2014} one-line hook`. Never write memory content directly into it.\n",
            "\n",
            "- Remove pointers to memories that are now stale, wrong, or superseded\n",
            "- Demote verbose entries: if an index line is over ~200 chars, it's carrying content that belongs in the topic file \u{2014} shorten the line, move the detail\n",
            "- Add pointers to newly important memories\n",
            "- Resolve contradictions \u{2014} if two files disagree, fix the wrong one\n",
            "\n",
            "### Reconcile memories against CLAUDE.md\n",
            "\n",
            "Project CLAUDE.md instructions are loaded in your system prompt. For each `feedback` or `project` memory, check whether it contradicts a CLAUDE.md instruction on the same topic:\n",
            "\n",
            "- **Memory is stale** \u{2014} CLAUDE.md and the memory describe different procedures for the same task: CLAUDE.md is the maintained, checked-in source. Delete the memory, or rewrite it to agree if it carries context worth keeping (the *why* is still useful but the *how* is wrong).\n",
            "- **CLAUDE.md may be stale** \u{2014} the memory is clearly dated after CLAUDE.md and explicitly corrects it: do NOT edit CLAUDE.md during a dream. Annotate the memory with \"contradicts CLAUDE.md \u{2014} verify which is current\" and list it in your summary so the user can update CLAUDE.md.\n",
            "- **Not a conflict** \u{2014} the memory adds detail CLAUDE.md doesn't cover, or narrows a CLAUDE.md rule with a stated reason. Leave it.\n",
            "\n",
            "A `feedback` memory's \"Why: the user corrected me\" framing is not evidence it's newer than CLAUDE.md \u{2014} CLAUDE.md may have been updated since.\n",
            "\n",
            "---\n",
            "\n",
            "Return a brief summary of what you consolidated, updated, or pruned. If nothing changed (memories are already tight), say so.\n",
            "\n",
            "## Additional context\n",
            "\n",
            "\n",
            "\n",
            "**Tool constraints for this run:** Shell access is restricted to read-only commands (`ls`, `find`, `grep`, `cat`, `stat`, `wc`, `head`, `tail`, and similar) plus deleting `.md` paths inside the memory directory. Anything else that writes, redirects to a file, or modifies state will be denied. Plan your exploration with this in mind \u{2014} no need to probe.\n",
            "\n",
            "Sessions since last consolidation ({session_count}):\n",
            "{session_lines}",
        ),
        memory_root = input.memory_root,
        transcript_root = input.transcript_root,
        session_count = input.session_ids.len(),
        session_lines = session_lines,
    )
}

/// The `input` of `collectDreamTouchedPaths`.
#[derive(Debug, Clone, Copy)]
pub struct CollectDreamTouchedPathsInput<'a> {
    /// `rootDir`.
    pub root_dir: &'a str,
    /// `toolCall`.
    pub tool_call: &'a ModelToolCall,
    /// `workingDirectory`.
    pub working_directory: &'a str,
    /// `workspaceRoot`.
    pub workspace_root: &'a str,
}

/// `collectDreamTouchedPaths(paths, input)`: adds the memory files a Write, Edit or `rm` call
/// names.
pub fn collect_dream_touched_paths(
    paths: &mut HashSet<String>,
    input: CollectDreamTouchedPathsInput<'_>,
) {
    if input.tool_call.name == "Write" || input.tool_call.name == "Edit" {
        let file_path = string_property(&input.tool_call.input, "file_path");
        let resolved = file_path
            .filter(|file_path| !file_path.is_empty())
            .and_then(|file_path| resolve_touched_path(file_path, &input));
        if let Some(resolved) = resolved {
            paths.insert(resolved);
        }
        return;
    }
    if input.tool_call.name != "Bash" {
        return;
    }
    let Some(command) = string_property(&input.tool_call.input, "command") else {
        return;
    };
    if command.is_empty() {
        return;
    }
    let analysis = analyze_bash_command(command);
    for invocation in &analysis.commands {
        if invocation.argv.first().map(String::as_str) != Some("rm") {
            continue;
        }
        for argument in invocation.argv.iter().skip(1) {
            if argument == "--" || argument.starts_with('-') {
                continue;
            }
            if let Some(resolved) = resolve_touched_path(argument, &input) {
                paths.insert(resolved);
            }
        }
    }
}

fn dream_lock_path(memory_root: &str) -> String {
    posix_normalize(&format!("{memory_root}/{DREAM_LOCK_FILE}"))
}

fn is_live_process(pid: i64) -> bool {
    if pid <= 1 {
        return false;
    }
    fs::metadata(format!("/proc/{pid}")).is_ok()
}

/// `Date.now()`.
fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn resolve_touched_path(
    file_path: &str,
    input: &CollectDreamTouchedPathsInput<'_>,
) -> Option<String> {
    if !file_path.ends_with(".md") {
        return None;
    }
    resolve_contained_memory_file_path(ResolveContainedMemoryFilePathInput {
        file_path,
        root_dir: input.root_dir,
        working_directory: input.working_directory,
        workspace_root: input.workspace_root,
    })
    .ok()
    .flatten()
}

fn string_property<'v>(value: &'v Value, property: &str) -> Option<&'v str> {
    value.as_object()?.get(property)?.as_str()
}

#[cfg(test)]
mod tests {
    //! Expected values pinned by `lanes/t8/step23_probe.ts` against the original. The lock
    //! functions touch the file system and are not tested here.
    use super::*;
    use serde_json::json;

    fn fnv(text: &str) -> u32 {
        text.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        })
    }

    #[test]
    fn timing_matches_the_original() {
        let day = 86_400_000;
        let got: Vec<AutoDreamTimingDecision> =
            [(0, 0), (1, 0), (0, day - 600_000), (0, day - 600_001)]
                .into_iter()
                .map(|(last_consolidated_at_ms, last_scan_at_ms)| {
                    evaluate_auto_dream_timing(EvaluateAutoDreamTimingInput {
                        last_consolidated_at_ms,
                        last_scan_at_ms,
                        now_ms: day,
                    })
                })
                .collect();
        let skip = AutoDreamTimingDecision::Skip {
            reason: AutoDreamSkipReason::MinimumInterval,
        };
        use AutoDreamTimingDecision::Scan;
        assert_eq!(got, vec![Scan, skip, Scan, Scan]);
        assert_eq!(
            AutoDreamSkipReason::ScanThrottled.as_str(),
            "scan-throttled"
        );
        let throttled = evaluate_auto_dream_timing(EvaluateAutoDreamTimingInput {
            last_consolidated_at_ms: 0,
            last_scan_at_ms: day - 1,
            now_ms: day,
        });
        assert_eq!(
            throttled,
            AutoDreamTimingDecision::Skip {
                reason: AutoDreamSkipReason::ScanThrottled
            }
        );
    }

    #[test]
    fn prompt_matches_the_original() {
        for (ids, hash, length, tail) in [
            (
                vec![],
                504_170_096_u32,
                4481,
                "Sessions since last consolidation (0):\n",
            ),
            (
                vec!["s-1".to_string(), "s-2".to_string()],
                3_836_235_669,
                4492,
                "Sessions since last consolidation (2):\n- s-1\n- s-2",
            ),
        ] {
            let prompt = build_memory_dream_prompt(BuildMemoryDreamPromptInput {
                memory_root: "/m/root",
                session_ids: &ids,
                transcript_root: "/t/io",
            });
            assert_eq!(prompt.encode_utf16().count(), length);
            assert_eq!(fnv(&prompt), hash);
            assert!(prompt.ends_with(tail));
        }
    }

    #[test]
    fn touched_paths_match_the_original() {
        let ws = "/t8-absent/ws";
        let root = "/t8-absent/ws/mem";
        let calls = [
            ("Write", json!({"file_path": format!("{root}/a.md")})),
            ("Edit", json!({"file_path": "mem/b.md"})),
            ("Write", json!({"file_path": format!("{root}/c.txt")})),
            ("Write", json!({"file_path": format!("{ws}/d.md")})),
            ("Read", json!({"file_path": format!("{root}/e.md")})),
            (
                "Bash",
                json!({"command": format!(
                    "rm -f {root}/f.md -- {root}/g.md && rm {root}/h.txt; ls {root}/i.md"
                )}),
            ),
            ("Bash", json!({"command": format!("rm -r {root}/j.md")})),
            ("Bash", json!({})),
        ];
        let mut paths = HashSet::new();
        for (name, input) in calls {
            let tool_call = ModelToolCall {
                id: "c".into(),
                name: name.into(),
                input,
                provider_executed: None,
            };
            collect_dream_touched_paths(
                &mut paths,
                CollectDreamTouchedPathsInput {
                    root_dir: root,
                    tool_call: &tool_call,
                    working_directory: ws,
                    workspace_root: ws,
                },
            );
        }
        let mut got: Vec<String> = paths.into_iter().collect();
        got.sort();
        let want: Vec<String> = ["a", "b", "f", "g", "j"]
            .iter()
            .map(|name| format!("{root}/{name}.md"))
            .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn pid_parse_matches_parse_int() {
        let got: Vec<Option<i64>> = [" 42\n", "12abc", "-7", "+9", "abc", "", "3.9"]
            .into_iter()
            .map(parse_pid)
            .collect();
        assert_eq!(
            got,
            vec![Some(42), Some(12), Some(-7), Some(9), None, None, Some(3)]
        );
    }
}
