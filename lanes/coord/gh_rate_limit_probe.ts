// What the original answers for the gh rate-limit hint cases pinned in
// crates/zc-core/src/tool/handlers/bash_gh_rate_limit.rs, with the clock under control.
// Run: ./x js lanes/coord/gh_rate_limit_probe.ts
import { getGhRateLimitHint } from "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/tool/handlers/bash-gh-rate-limit.ts";

let now = 1_000_000;
Date.now = () => now;
const limited = "gh: API rate limit exceeded for user";
const rows: [string, string, string, number][] = [
  ["not gh", "git status", limited, 1_000_000],
  ["gh auth", "gh auth status", limited, 1_000_000],
  ["gh two spaces help", "gh  help", limited, 1_000_000],
  ["output fine", "gh pr list", "all good", 2_000_000],
  ["sigh", "sigh pr list", limited, 2_000_000],
  ["first hint", "gh pr list", limited, 2_000_000],
  ["within the minute", "cd x && gh api repos", "exceeded a secondary rate limit", 2_059_999],
  ["after it, behind then", "if true; then gh issue list; fi", "rate_limited", 2_060_000],
  ["a minute later, pipe", "true | gh api x", "API rate limit already exceeded", 2_120_000],
];
for (const [name, command, output, at] of rows) {
  now = at;
  const hint = getGhRateLimitHint(command, output);
  console.log(`${name}\t${hint === undefined ? "none" : "hint:" + hint.length}`);
}
