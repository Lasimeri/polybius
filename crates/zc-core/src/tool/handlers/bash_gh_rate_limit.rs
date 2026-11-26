//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-gh-rate-limit.ts`: a hint for
//! the model when a `gh` command ran into GitHub's rate limit, given at most once a minute.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use zc_regex::JsRegex;

const GH_RATE_LIMIT_HINT_COOLDOWN_MS: u64 = 60_000;
const GH_COMMAND_RE: &str =
    r"(?:^|[;&|]|\b(?:then|do)\b)\s*gh\s+(?!auth\b|help\b|version\b|alias\b|completion\b|config\b)";
const GH_RATE_LIMIT_RE: &str =
    r"API rate limit (?:already )?exceeded|exceeded a secondary rate limit|\bRATE_LIMITED\b";
const GH_RATE_LIMIT_HINT: &str = "<system-reminder>GitHub API rate limit exceeded (5,000/hr shared across all tools and agents). Run `gh api rate_limit --jq .resources` and sleep until reset before further gh calls. If polling in a loop, use ScheduleWakeup instead of retrying.</system-reminder>";

/// The time before which no further hint is given (the module state of the original).
static NEXT_GH_RATE_LIMIT_HINT_AT: AtomicU64 = AtomicU64::new(0);

/// The hint, when `command` runs `gh` against the API, `output` shows the rate limit, and the
/// last hint is at least a minute old. `now_ms` is the wall clock in milliseconds.
pub fn get_gh_rate_limit_hint(command: &str, output: &str, now_ms: u64) -> Option<&'static str> {
    static COMMAND: OnceLock<JsRegex> = OnceLock::new();
    static LIMIT: OnceLock<JsRegex> = OnceLock::new();
    let command_re =
        COMMAND.get_or_init(|| JsRegex::new(GH_COMMAND_RE, "").expect("the gh pattern is valid"));
    let limit_re = LIMIT
        .get_or_init(|| JsRegex::new(GH_RATE_LIMIT_RE, "i").expect("the limit pattern is valid"));
    if !command_re.is_match(command) || !limit_re.is_match(output) {
        return None;
    }
    if now_ms < NEXT_GH_RATE_LIMIT_HINT_AT.load(Ordering::Relaxed) {
        return None;
    }
    NEXT_GH_RATE_LIMIT_HINT_AT.store(now_ms + GH_RATE_LIMIT_HINT_COOLDOWN_MS, Ordering::Relaxed);
    Some(GH_RATE_LIMIT_HINT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row is what the original answers for the same calls in the same order
    /// (lanes/coord/gh_rate_limit_probe.ts). One test owns the shared state.
    #[test]
    fn the_hint_comes_for_gh_api_commands_at_the_limit_and_then_rests_a_minute() {
        let limited = "gh: API rate limit exceeded for user";
        let hinted = |command: &str, output: &str, now_ms: u64| {
            get_gh_rate_limit_hint(command, output, now_ms).is_some()
        };
        // Not a gh command, and an exempt gh subcommand: no hint.
        assert!(!hinted("git status", limited, 1_000_000));
        assert!(!hinted("gh auth status", limited, 1_000_000));
        // Two spaces defeat the exemption, in the original too: the pattern backs off to one
        // space, and the look-ahead then sees a space where it tests for `help`.
        assert!(hinted("gh  help", limited, 1_000_000));
        // Output without the limit, and a word that merely ends in gh: no hint.
        assert!(!hinted("gh pr list", "all good", 2_000_000));
        assert!(!hinted("sigh pr list", limited, 2_000_000));

        let hint = get_gh_rate_limit_hint("gh pr list", limited, 2_000_000);
        assert_eq!(hint.map(str::len), Some(261));
        assert!(
            hint.is_some_and(|text| text.starts_with("<system-reminder>GitHub API rate limit"))
        );
        // Within the minute: silence, for any gh command.
        assert!(!hinted(
            "cd x && gh api repos",
            "exceeded a secondary rate limit",
            2_059_999
        ));
        // After it: the hint again, also behind `then` and for the marker in lower case.
        assert!(hinted(
            "if true; then gh issue list; fi",
            "rate_limited",
            2_060_000
        ));
        assert!(hinted(
            "true | gh api x",
            "API rate limit already exceeded",
            2_120_000
        ));
    }
}
