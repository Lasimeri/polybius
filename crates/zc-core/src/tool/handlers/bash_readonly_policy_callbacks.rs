//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-callbacks.ts`.
//!
//! Ported so far: `is_sed_in_place_option`. NOT YET PORTED: the per-command callbacks of the
//! read-only policy (jq, sed scripts, find actions, ...); they come with the policy tables.

/// `sed`'s in-place option in any of its spellings.
pub fn is_sed_in_place_option(word: &str) -> bool {
    word.starts_with("-i") || word == "--in-place" || word.starts_with("--in-place=")
}
