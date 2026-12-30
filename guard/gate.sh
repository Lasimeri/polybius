#!/bin/sh
# Layer 5 of the guard (see guard/README.md): the coordinator's acceptance gate.
#
# Usage: guard/gate.sh [tree]     check a tree (default: the main worktree; a lane worktree is
#                                 checked against the same pinned manifest)
#        guard/gate.sh --pin      re-pin the manifest from the main worktree (coordinator only,
#                                 after a deliberate guard change)
# Checks: guard files and vendor/ equal the manifest kept outside the repo; the hook binary,
# the git hooks and the Claude Code hook entry are in place; Cargo.lock holds only workspace
# crates and allowlisted crates.io packages; vendor/ equals the allowlist; manifests carry no
# git, patch, replace, rename or outside-path dependency; no banned terminal crate name in any
# manifest or Rust file; build scripts, include! and #[path] only in coordinator crates; every
# Rust file is in the port ledger; main is where the coordinator left it.
# Exit status: 0 when every check passes, 1 otherwise. Prints one line per check.
set -eu
BASE=/path/to/polybius-dev
MAIN=$BASE/Rust-Port
STATE=$BASE/guard-manifest
HOOKBIN=$HOME/.claude/hooks/rustport-guard
SETTINGS=$HOME/.claude/settings.json
BAN_RS='(?<![A-Za-z0-9_-])(ratatui|crossterm|termion|termwiz)|(?<![A-Za-z0-9_-])termina(?![A-Za-z])|(?<![A-Za-z0-9_-])(cursive|tui|tui_[a-z0-9_]+)::'
BAN_TOML='(?<![A-Za-z0-9_/.-])(tui-[a-z0-9-]*|tui|cursive[a-z0-9_-]*)"?\s*=|"(tui|tui-[a-z0-9-]*|cursive[a-z0-9_-]*)"'
# A path segment below one of this workspace's own roots (crate, self, super, polybius, xksm, zc_*)
# is a module of the port and not an outside crate: OWN_SED takes its name out of a line before
# BAN_RS is asked. It is the rule of below_own_root in guard/hook/rustport-guard.c; a path that
# begins at a banned name, or at any outside root, stays refused.
OWN_SED=':a
s/(^|[^A-Za-z0-9_:])((crate|self|super|polybius|xksm|zc_[a-z0-9_]+)(::[A-Za-z0-9_]+)*)::tui(_[a-z0-9_]+)?::/\1\2::PORT_MODULE::/
ta'
COORD_CRATES='zc-term polybius xksm'

guard_hashes() { # $1 = tree; prints "<sha256>  <relative path>" for every guard file, sorted
    (cd "$1" && {
        for f in Cargo.toml Cargo.lock .cargo/config.toml .gitignore x AGENTS.md; do [ -f "$f" ] && echo "$f"; done
        find guard -type f
        find crates -maxdepth 2 \( -name Cargo.toml -o -name build.rs \) -type f
    } | LC_ALL=C sort | xargs -d '\n' sha256sum)
}
vendor_hash() { (cd "$1" && find vendor -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1); }
external_hashes() { sha256sum "$HOOKBIN" "$MAIN/.git/hooks/pre-commit" "$MAIN/.git/hooks/reference-transaction"; }

if [ "${1:-}" = --pin ]; then
    guard_hashes "$MAIN" > "$STATE/guard.sha256"
    vendor_hash "$MAIN" > "$STATE/vendor.sha256"
    external_hashes > "$STATE/external.sha256"
    git -C "$MAIN" rev-parse main > "$STATE/main.head"
    echo "pinned: $(wc -l < "$STATE/guard.sha256") guard files, vendor $(cut -c1-16 "$STATE/vendor.sha256"), main $(cut -c1-12 "$STATE/main.head")"
    exit 0
fi

tree=${1:-$MAIN}
fail=0
bad() { echo "GATE FAIL  $*"; fail=$((fail + 1)); }
ok() { echo "gate ok    $*"; }

# 1. guard files, vendor and external pieces equal the manifest
if guard_hashes "$tree" | cmp -s - "$STATE/guard.sha256"; then ok "guard files equal the manifest ($(wc -l < "$STATE/guard.sha256") files)"
else bad "guard files differ from the manifest:"; guard_hashes "$tree" | diff - "$STATE/guard.sha256" | grep '^[<>]' | cut -c1-3,69- | head -20; fi
if [ "$(vendor_hash "$tree")" = "$(cat "$STATE/vendor.sha256")" ]; then ok "vendor/ equals the manifest"; else bad "vendor/ differs from the manifest"; fi
if external_hashes | cmp -s - "$STATE/external.sha256"; then ok "hook binary and git hooks equal the manifest"; else bad "hook binary or git hooks differ from the manifest"; fi
if jq -e --arg c "$HOOKBIN" '[.hooks.PreToolUse[]?.hooks[]?.command] | index($c) != null' "$SETTINGS" > /dev/null; then ok "Claude Code PreToolUse hook is registered"; else bad "Claude Code PreToolUse hook is not registered"; fi

# 2. Cargo.lock: workspace crates or allowlisted crates.io packages only
lockbad=$(awk -v allowfile="$tree/guard/allow.txt" -v banfile="$tree/guard/banned.txt" '
    BEGIN {
        while ((getline l < allowfile) > 0) if (l != "" && l !~ /^#/) allow[l] = 1
        while ((getline l < banfile) > 0) if (l != "" && l !~ /^#/) { split(l, p, " "); ban[++nb] = p[1] " " p[2] }
    }
    function judge(    i, p) {
        if (name == "") return
        n++
        for (i = 1; i <= nb; i++) { split(ban[i], p, " ")
            if ((p[1] == "exact" && name == p[2]) || (p[1] == "prefix" && index(name, p[2]) == 1)) { print name ": banned"; return } }
        if (src == "") { if (name !~ /^zc-/ && name != "polybius" && name != "xksm") print name ": path package outside the workspace"; return }
        if (src != "registry+https://github.com/rust-lang/crates.io-index") { print name ": source " src; return }
        if (!(name in allow)) print name ": not in allow.txt"
    }
    /^\[\[package\]\]/ { judge(); name = ""; src = "" }
    /^name = / { gsub(/^name = "|"$/, ""); name = $0 }
    /^source = / { gsub(/^source = "|"$/, ""); src = $0 }
    END { judge(); if (n == 0) print "no packages found" }' "$tree/Cargo.lock")
if [ -z "$lockbad" ]; then ok "Cargo.lock: $(grep -c '^name = ' "$tree/Cargo.lock") packages, all workspace or allowlisted"; else bad "Cargo.lock:"; echo "$lockbad"; fi

# 3. vendor/ holds exactly the allowlist
vnames=$(for d in "$tree"/vendor/*/; do awk '/^\[package\]/{p=1} p && /^name = /{gsub(/^name = "|"$/,""); print; exit}' "$d/Cargo.toml"; done | LC_ALL=C sort -u)
if [ "$vnames" = "$(LC_ALL=C sort -u "$tree/guard/allow.txt")" ]; then ok "vendor/ crate names equal allow.txt ($(echo "$vnames" | wc -l) names)"; else bad "vendor/ crate names differ from allow.txt"; fi

# 4. manifests: no git, patch, replace, rename, alternate registry or outside path
manbad=$(cd "$tree" && grep -nHP '^\s*\[(patch|replace)|\bgit\s*=|\bpackage\s*=|\bregistry\s*=|\bpath\s*=\s*"(?!\.\./zc-[a-z0-9-]+"|\.\./polybius"|\.\./xksm")' Cargo.toml crates/*/Cargo.toml || true)
if [ -z "$manbad" ]; then ok "manifests: no git, patch, replace, rename or outside-path dependency"; else bad "manifests:"; echo "$manbad"; fi

# 5. no banned terminal crate name in manifests or Rust files
tokbad=$(cd "$tree" && { grep -rnP "$BAN_RS" --include='*.rs' crates 2>/dev/null | sed -E "$OWN_SED" | grep -P "$BAN_RS" || true; grep -nHP "$BAN_RS|$BAN_TOML" Cargo.toml Cargo.lock crates/*/Cargo.toml 2>/dev/null || true; } | head -20)
if [ -z "$tokbad" ]; then ok "no banned terminal crate name in manifests, lock or Rust files"; else bad "banned terminal crate name:"; echo "$tokbad"; fi

# 6. build scripts, include! and #[path] only in coordinator crates
escbad=$(cd "$tree" && {
    find crates -name build.rs
    grep -rlP '\binclude\s*!\s*\(|#\s*!?\s*\[\s*path\b' --include='*.rs' crates 2>/dev/null || true
} | while read -r f; do c=$(echo "$f" | cut -d/ -f2); case " $COORD_CRATES " in *" $c "*) ;; *) echo "$f" ;; esac; done)
if [ -z "$escbad" ]; then ok "build scripts, include! and #[path] only in coordinator crates"; else bad "build script, include! or #[path] outside coordinator crates:"; echo "$escbad"; fi

# 7. every Rust file is in the port ledger
if [ -f "$tree/ledger/rust-files.txt" ]; then
    unl=$(cd "$tree" && git ls-files -co --exclude-standard 'crates/*.rs' | LC_ALL=C sort | LC_ALL=C comm -23 - ledger/rust-files.txt)
    if [ -z "$unl" ]; then ok "every Rust file is in the ledger"; else bad "Rust files not in the ledger:"; echo "$unl" | head -20; fi
else
    echo "gate note  no ledger yet (ledger/rust-files.txt): the unlisted-file check is not active"
fi

# 8. main is where the coordinator left it
if [ "$(git -C "$MAIN" rev-parse main)" = "$(cat "$STATE/main.head")" ]; then ok "main is at the pinned commit"; else bad "main moved without a pin: $(git -C "$MAIN" rev-parse --short main)"; fi

[ "$fail" -eq 0 ] && { echo "GATE PASS  $tree"; exit 0; }
echo "GATE: $fail check(s) failed for $tree"
exit 1
