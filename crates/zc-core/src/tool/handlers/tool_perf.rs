//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/tool-perf.ts`: the execution
//! telemetry a tool output carries (command hash, command category, safe command identity) and
//! the helpers that compact, merge and attach it.
//!
//! Differences from the TypeScript:
//! - `attachToolExecutionTelemetry` defines a non-enumerable `perf` property on any object. Here
//!   an output type that can carry telemetry implements [`ToolTelemetryCarrier`]; the Bash
//!   output keeps it in its `perf` field, and the handler's JSON value leaves it out, as
//!   `JSON.stringify` leaves out the non-enumerable property.
//! - `createHash("sha256")` is a small SHA-256 written here: zc-core has no hashing dependency
//!   and the dependency set is closed. It is checked against the original's hashes.
//! - `elapsedMsSince` reads the clock it is given instead of `Date.now()`.
//! - NOT YET PORTED (lane t2, stage 3): the lookup of a single safe command name in
//!   `BASH_COMMAND_REGISTRY` (`generated/bash-command-registry.ts`). Until then a single
//!   parsed command (the simple subset of `bash_command_parser`) gets its count and the name
//!   `"other"` where the original names a registered executable (`echo`, `ls`, ...). Telemetry
//!   only; nothing the model reads.

use std::sync::OnceLock;

use serde_json::Value;
use zc_contracts::tools::bash::BashOutput;
use zc_contracts::tools::performance::{FileSystemWorkspaceKind, ToolExecutionTelemetry};
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;
use zc_rt::Clock;

use super::bash_command_parser::analyze_bash_command;
use crate::tool::types::{ToolExecutionContext, ToolRuntimeScope};

const COMMAND_HASH_LENGTH: usize = 16;
const COMMAND_HASH_EDGE_CHARS: i64 = 4096;
const COMMAND_CLASSIFY_PREFIX_CHARS: i64 = 2048;
const MAX_COMMAND_IDENTITY_PARSE_CHARS: usize = 8 * 1024;

/// `Math.max(0, Math.round(ms))`, with 0 for a value that is not finite.
pub fn round_non_negative_ms(ms: f64) -> i64 {
    if !ms.is_finite() {
        return 0;
    }
    let floor = ms.floor();
    let rounded = if ms - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    };
    if rounded <= 0.0 { 0 } else { rounded as i64 }
}

/// The milliseconds since `started_at` (epoch milliseconds) on `clock`, rounded, never negative.
pub fn elapsed_ms_since(started_at: f64, clock: &dyn Clock) -> i64 {
    round_non_negative_ms(clock.wall_ms() as f64 - started_at)
}

/// A short stable hash of a command: SHA-256 over its UTF-16 length, a NUL, its first 4096
/// UTF-16 units and, for a longer command, a NUL and its last 4096 units; the first 16 hex
/// digits.
pub fn command_hash(command: &str) -> String {
    let length = zc_json::utf16::len(command);
    let mut hash = Sha256::new();
    hash.update(length.to_string().as_bytes());
    hash.update(b"\0");
    hash.update(zc_json::utf16::slice(command, 0, COMMAND_HASH_EDGE_CHARS).as_bytes());
    if length as i64 > COMMAND_HASH_EDGE_CHARS {
        hash.update(b"\0");
        hash.update(zc_json::utf16::slice_from(command, -COMMAND_HASH_EDGE_CHARS).as_bytes());
    }
    let digest = hash.finish();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex.truncate(COMMAND_HASH_LENGTH);
    hex
}

fn classify_patterns() -> &'static [(JsRegex, &'static str); 6] {
    static PATTERNS: OnceLock<[(JsRegex, &'static str); 6]> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let regex = |source: &str| JsRegex::new(source, "u").expect("the category regex is valid");
        [
            (
                regex(r"\b(?:npm|pnpm|yarn|bun)\s+(?:test|run\s+test|vitest|jest)\b"),
                "test",
            ),
            (
                regex(r"\b(?:npm|pnpm|yarn|bun)\s+(?:install|add|update|remove)\b"),
                "package",
            ),
            (regex(r"\bgit\b"), "git"),
            (regex(r"\b(?:rg|grep|find|fd)\b"), "search"),
            (
                regex(r"\b(?:npm|pnpm|yarn|bun)\s+(?:run\s+)?(?:build|compile)\b"),
                "build",
            ),
            (regex(r"\b(?:curl|wget|gh\s+api)\b"), "network"),
        ]
    })
}

/// The category of a command, read from a bounded prefix only (a large here-document or inline
/// script must not be copied or scanned for telemetry, and `npm test` inside its body must not
/// decide the category).
pub fn classify_command(command: &str) -> &'static str {
    let prefix = zc_json::utf16::slice(command, 0, COMMAND_CLASSIFY_PREFIX_CHARS);
    let normalized = prefix.trim_start_matches(is_js_whitespace).to_lowercase();
    if normalized.is_empty() {
        return "empty";
    }
    classify_patterns()
        .iter()
        .find(|(pattern, _)| pattern.is_match(&normalized))
        .map_or("other", |(_, category)| category)
}

/// `Pick<CommandExecutionTelemetry, "count" | "name">`: how many commands a command line holds
/// and the name it may report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandIdentity {
    /// The number of simple commands (absent for a command too large to parse for telemetry).
    pub count: Option<i64>,
    /// A public executable name, or a fixed bucket (`empty`, `compound`, `other`).
    pub name: String,
}

/// The identity of a command that may reach a trace: only a static executable name from the
/// public command registry, never a raw token.
pub fn classify_safe_command_identity(command: &str) -> CommandIdentity {
    // The category and the hash are bounded already, but the safe name hands the whole command
    // to the parser; telemetry must not cost O(n) for a huge command, so it gives up the count.
    if zc_json::utf16::len(command) > MAX_COMMAND_IDENTITY_PARSE_CHARS {
        return CommandIdentity {
            count: None,
            name: "other".to_string(),
        };
    }
    let analysis = analyze_bash_command(command);
    let command_count = analysis.commands.len() as i64;
    if command.trim_matches(is_js_whitespace).is_empty() {
        return CommandIdentity {
            count: Some(0),
            name: "empty".to_string(),
        };
    }
    if analysis.has_parse_errors || analysis.has_unsupported_syntax || analysis.has_dynamic_words {
        return CommandIdentity {
            count: Some(command_count),
            name: "other".to_string(),
        };
    }
    if command_count != 1 {
        return CommandIdentity {
            count: Some(command_count),
            name: if command_count > 1 {
                "compound"
            } else {
                "other"
            }
            .to_string(),
        };
    }
    // Privacy boundary: only a static executable name of the public registry may reach a remote
    // trace. The registry lookup is the stage-3 port (see the module text); until then no name
    // passes it.
    CommandIdentity {
        count: Some(command_count),
        name: "other".to_string(),
    }
}

/// Whether the workspace of a call is local (a subagent's is unknown).
pub fn workspace_kind(context: &ToolExecutionContext) -> FileSystemWorkspaceKind {
    if context.runtime_scope == Some(ToolRuntimeScope::Subagent) {
        FileSystemWorkspaceKind::Unknown
    } else {
        FileSystemWorkspaceKind::Local
    }
}

/// The UTF-8 size of a text.
pub fn file_byte_count(content: &str) -> usize {
    content.len()
}

/// The telemetry an output object carries under `perf`, compacted.
pub fn read_tool_execution_telemetry(output: &Value) -> Option<ToolExecutionTelemetry> {
    let perf = output.as_object()?.get("perf")?;
    if !perf.is_object() {
        return None;
    }
    let perf: ToolExecutionTelemetry = serde_json::from_value(perf.clone()).ok()?;
    compact_tool_execution_telemetry(&perf)
}

/// The telemetry without its absent parts; `None` when nothing is left.
pub fn compact_tool_execution_telemetry(
    perf: &ToolExecutionTelemetry,
) -> Option<ToolExecutionTelemetry> {
    let compact = ToolExecutionTelemetry {
        total_ms: perf.total_ms,
        permission_wait_ms: perf.permission_wait_ms,
        detail: perf.detail.clone(),
    };
    (compact.total_ms.is_some() || compact.permission_wait_ms.is_some() || compact.detail.is_some())
        .then_some(compact)
}

/// `Object.assign({}, ...items)` over telemetry objects, compacted: a later item's present part
/// replaces an earlier one.
pub fn merge_tool_execution_telemetry(
    items: &[Option<&ToolExecutionTelemetry>],
) -> Option<ToolExecutionTelemetry> {
    let mut merged = ToolExecutionTelemetry::default();
    for item in items.iter().flatten() {
        if item.total_ms.is_some() {
            merged.total_ms = item.total_ms;
        }
        if item.permission_wait_ms.is_some() {
            merged.permission_wait_ms = item.permission_wait_ms;
        }
        if item.detail.is_some() {
            merged.detail = item.detail.clone();
        }
    }
    compact_tool_execution_telemetry(&merged)
}

/// An output that can carry execution telemetry beside its fields (the TypeScript defines a
/// non-enumerable `perf` property on the object).
pub trait ToolTelemetryCarrier {
    /// Stores the telemetry.
    fn set_tool_execution_telemetry(&mut self, perf: ToolExecutionTelemetry);
}

impl ToolTelemetryCarrier for BashOutput {
    fn set_tool_execution_telemetry(&mut self, perf: ToolExecutionTelemetry) {
        self.perf = Some(perf);
    }
}

/// Attaches `perf` to `output` when there is any.
pub fn attach_tool_execution_telemetry<T: ToolTelemetryCarrier>(
    mut output: T,
    perf: Option<ToolExecutionTelemetry>,
) -> T {
    if let Some(perf) = perf {
        output.set_tool_execution_telemetry(perf);
    }
    output
}

/// The lowercase hex SHA-256 of `data` (the crate's tests compare digests the original printed).
#[cfg(test)]
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(data);
    hash.finish()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

// ---- SHA-256 (FIPS 180-4) ----

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// An incremental SHA-256.
struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    filled: usize,
    length: u64,
}

impl Sha256 {
    fn new() -> Sha256 {
        Sha256 {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            block: [0; 64],
            filled: 0,
            length: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.length += data.len() as u64;
        while !data.is_empty() {
            let take = (64 - self.filled).min(data.len());
            self.block[self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled == 64 {
                let block = self.block;
                self.compress(&block);
                self.filled = 0;
            }
        }
    }

    fn finish(mut self) -> [u8; 32] {
        let bit_length = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        while self.filled != 56 {
            self.update(&[0]);
        }
        self.update(&bit_length.to_be_bytes());
        let mut digest = [0u8; 32];
        for (chunk, word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *chunk = word.to_be_bytes();
        }
        digest
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (slot, chunk) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*chunk);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (k, word) in SHA256_K.iter().zip(w) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(*k)
                .wrapping_add(word);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use zc_contracts::tools::performance::{
        CommandExecutionTelemetry, ToolCommandStatus, ToolExecutionTelemetryDetail,
    };

    use super::*;

    // Every expected value below was printed by the original: ./x js lanes/t2/exec_probe.ts.

    #[test]
    fn rounding_matches_math_round_clamped_at_zero() {
        let cases = [
            (12.4, 12),
            (12.5, 13),
            (-3.0, 0),
            (f64::NAN, 0),
            (f64::INFINITY, 0),
            (0.5, 1),
            (1.5, 2),
            (2.5, 3),
            (-0.4, 0),
        ];
        for (value, expected) in cases {
            assert_eq!(round_non_negative_ms(value), expected, "{value}");
        }
    }

    #[test]
    fn command_hashes_equal_the_original() {
        let astral = "\u{1f600}";
        let long = format!("{}{astral}{}\u{e9}", "a".repeat(4095), "b".repeat(5000));
        let cases = [
            (String::new(), "e4f60d0aa6d7f3d3"),
            ("echo hello".to_string(), "5924c5a73954bba4"),
            ("make".to_string(), "748eb6403a1ed4c2"),
            ("sleep 9".to_string(), "84f6b8dbad952359"),
            ("x".to_string(), "e37c5eab78c34f0f"),
            ("big".to_string(), "270efdcd32dc3b02"),
            ("cd /".to_string(), "95a1fac76bc5ba37"),
            ("tool".to_string(), "dcbd242d439e1e9e"),
            ("ls -la".to_string(), "529c93ed87945f23"),
            (format!("h\u{e9}{astral}"), "882caa220912fa21"),
            (long, "d080aae8d803d8ca"),
            ("z".repeat(4096), "d21730345af3c7d2"),
            ("z".repeat(4097), "721faff1a0b4a3b2"),
        ];
        for (command, expected) in cases {
            assert_eq!(command_hash(&command), expected, "{command:.40}");
        }
    }

    #[test]
    fn categories_equal_the_original() {
        let cases = [
            ("", "empty"),
            ("   ", "empty"),
            ("npm test", "test"),
            ("  pnpm run test", "test"),
            ("bun vitest", "test"),
            ("yarn jest x", "test"),
            ("npm install x", "package"),
            ("bun add y", "package"),
            ("git status", "git"),
            ("cd a && git log", "git"),
            ("rg foo", "search"),
            ("grep -r x .", "search"),
            ("find . -name x", "search"),
            ("fd x", "search"),
            ("npm run build", "build"),
            ("pnpm compile", "build"),
            ("curl http://x", "network"),
            ("wget y", "network"),
            ("gh api /user", "network"),
            ("gh pr list", "other"),
            ("NPM TEST", "test"),
            ("echo legit", "other"),
            ("ls\u{a0}git", "git"),
            ("bundle exec rg", "search"),
            ("npm\ttest", "test"),
        ];
        for (command, expected) in cases {
            assert_eq!(classify_command(command), expected, "{command:?}");
        }
        assert_eq!(
            classify_command(&format!("{} git", "a".repeat(2047))),
            "other"
        );
        assert_eq!(
            classify_command(&format!("{} git", "a".repeat(2048))),
            "other"
        );
    }

    #[test]
    fn identities_without_the_parser_equal_the_original() {
        let empty = CommandIdentity {
            count: Some(0),
            name: "empty".to_string(),
        };
        assert_eq!(classify_safe_command_identity(""), empty);
        assert_eq!(classify_safe_command_identity("   "), empty);
        assert_eq!(
            classify_safe_command_identity(&"x".repeat(8193)),
            CommandIdentity {
                count: None,
                name: "other".to_string()
            }
        );
    }

    #[test]
    fn compact_and_merge_drop_absent_parts() {
        assert_eq!(
            compact_tool_execution_telemetry(&ToolExecutionTelemetry::default()),
            None
        );
        let some = ToolExecutionTelemetry {
            total_ms: Some(3),
            permission_wait_ms: None,
            detail: Some(ToolExecutionTelemetryDetail::Command {
                command: CommandExecutionTelemetry {
                    run_ms: None,
                    first_output_ms: None,
                    no_output_ms: None,
                    exit_code: None,
                    timed_out: None,
                    output_bytes: None,
                    category: None,
                    name: None,
                    count: None,
                    status: ToolCommandStatus::Completed,
                    hash: None,
                },
            }),
        };
        assert_eq!(
            serde_json::to_string(&compact_tool_execution_telemetry(&some)).unwrap(),
            r#"{"totalMs":3,"detail":{"kind":"command","command":{"status":"completed"}}}"#
        );
        let first = ToolExecutionTelemetry {
            total_ms: Some(1),
            ..ToolExecutionTelemetry::default()
        };
        let last = ToolExecutionTelemetry {
            total_ms: Some(5),
            permission_wait_ms: Some(2),
            detail: None,
        };
        assert_eq!(
            serde_json::to_string(&merge_tool_execution_telemetry(&[
                Some(&first),
                None,
                Some(&last)
            ]))
            .unwrap(),
            r#"{"totalMs":5,"permissionWaitMs":2}"#
        );
    }
}
