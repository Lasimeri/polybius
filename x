#!/bin/sh
# Build wrapper for the ZCodium Rust port. Every cargo call in this repo goes through it: it pins
# the private cargo home, gives each lane its own target directory, runs from the workspace
# root (so diagnostic paths are repo-relative) and always builds offline against the locked,
# vendored allowlist.
#
#   ./x build|check|test|clippy [cargo arguments]
#   ZC_LANE=<lane> ./x mine [cargo check arguments]   your lane's diagnostics only, plus crate totals
#   ZC_LANE=<lane> ./x clippy-mine [cargo arguments]   clippy findings in your lane's files only
#   ZC_LANE=<lane> ./x fmt-mine                        rustfmt on your lane's files only
#   ./x claim <lane>                                   bind this agent to a lane (done by the hook)
#   ./x js <script> [args]                             run your script under bun (no network) to observe the npm reference
#   ./x fmt [cargo fmt arguments]                      coordinator only (formats whole crates)
#
# ZC_LANE selects the lane (default "main"): target directory target/<lane>, up to 8 build jobs.
set -eu
BASE=/path/to/polybius-dev
STATE=$BASE/guard-manifest
lane=${ZC_LANE:-main}
case $lane in '' | *[!a-z0-9-]*) echo "x: ZC_LANE must be a lane name (a-z, 0-9, -)" >&2; exit 64 ;; esac
# Up to 8 build jobs for every lane (ZC_JOBS overrides).
jobs=${ZC_JOBS:-8}
export CARGO_HOME="$BASE/cargo-home" CARGO_TARGET_DIR="$BASE/target/$lane"
# Tests that compare with the reference tree beside the repository skip when it is missing (a
# public clone has none); here it must exist, so its absence is a failure.
export ZC_REF_REQUIRED=1
# The coordinator's own builds default to this machine's model endpoint (lane builds do not).
[ "$lane" = main ] && export POLYBIUS_DEFAULT_BASE_URL="http://127.0.0.1:<model-port>/v1"
cd "$BASE/Rust-Port"
[ $# -ge 1 ] || { echo "usage: ./x build|check|test|clippy|mine|clippy-mine|fmt-mine|claim|js|fmt [args]" >&2; exit 64; }
cmd=$1
shift
list=$STATE/lanes/$lane.files
case $cmd in
    test)
        # Tests never see the real home: every run gets a fresh, empty HOME under the lane's
        # target directory. Code under test that derives a path from HOME (the command execution
        # adapter's output and shell snapshot directories, a default session database, a default
        # configuration file) writes there, not into the user's own data.
        test_home="$CARGO_TARGET_DIR/test-home/$(date +%Y%m%d-%H%M%S)-$$"
        mkdir -p "$test_home"
        HOME="$test_home" exec cargo test --offline --locked -j "$jobs" "$@"
        ;;
    build | check | clippy) exec cargo "$cmd" --offline --locked -j "$jobs" "$@" ;;
    mine)
        [ -f "$list" ] || { echo "x mine: set ZC_LANE to your lane name" >&2; exit 64; }
        out=$(cargo check --offline --locked -j "$jobs" --all-targets --message-format short "$@" 2>&1) || true
        printf '%s\n' "$out" | grep -F -f "$list" || echo "(no diagnostics in lane $lane's files)"
        printf '%s\n' "$out" | awk -v lane="$lane" '/^crates\/.*: error/ { e++ } /^crates\/.*: warning/ { w++ }
            END { printf "whole build: %d errors and %d warnings in all files (lane %s lines are above)\n", e, w, lane }'
        ;;
    clippy-mine)
        [ -f "$list" ] || { echo "x clippy-mine: set ZC_LANE to your lane name" >&2; exit 64; }
        rc=0
        out=$(cargo clippy --offline --locked -j "$jobs" --all-targets --message-format short "$@" 2>&1) || rc=$?
        printf '%s\n' "$out" | grep -F -f "$list" || echo "(no clippy findings in lane $lane's files)"
        # A failed run proves nothing about the lane: cargo stops at the first crate that does
        # not compile, and the crates after it (often the lane's own) are never checked.
        if [ "$rc" -ne 0 ]; then
            printf '%s\n' "$out" | awk -v rc="$rc" '/^crates\/.*: error/ { e++ }
                END { printf "x clippy-mine: THE RUN FAILED (cargo exit %d, %d error lines in all files): files after the failing crate were NOT checked\n", rc, e }'
            exit 1
        fi
        ;;
    fmt-mine)
        [ -f "$list" ] || { echo "x fmt-mine: set ZC_LANE to your lane name" >&2; exit 64; }
        while IFS= read -r file; do
            case $file in *.rs) [ -f "$file" ] && rustfmt --edition 2024 "$file" ;; esac
        done < "$list"
        ;;
    claim)
        [ $# -eq 1 ] || { echo "usage: ./x claim <lane>" >&2; exit 64; }
        if [ -f "$STATE/claims/$1" ]; then echo "lane $1 is claimed by agent $(cat "$STATE/claims/$1")"
        else echo "lane $1 is NOT claimed (unknown lane, or you are not a lane agent)"; exit 1; fi
        ;;
    js)
        # Runs a script of yours under bun to observe reference behaviour of the npm packages in ref/.
        # No network (jailed to localhost); packages resolve from the reference tree.
        # bun fills its package cache under HOME before the first line of a script runs, and the
        # original under test keeps its data root under HOME: a probe never starts with a home
        # outside the project. Run it as: HOME=$PWD/lanes/<lane>/scratch/home ./x js <script>
        case "${HOME:-}" in
            *"/../"* | *"/..") echo "x js: refused: HOME must not hold a '..' component" >&2; exit 78 ;;
            "$BASE"/*) ;;
            *) echo "x js: refused: HOME must lie inside $BASE, for example HOME=\$PWD/lanes/<lane>/scratch/home" >&2; exit 78 ;;
        esac
        exec env LD_PRELOAD=/path/to/netjail.so ZCODE_NETJAIL_HOSTS=localhost \
            ZCODE_NETJAIL_LOG="$BASE/ref/netjail-deny-lanes.log" TMPDIR="$BASE/ref/tmp" \
            NODE_PATH="$BASE/ref/ZCodium-build/node_modules" bun "$@"
        ;;
    fmt) exec cargo fmt "$@" ;;
    *) echo "x: unknown command '$cmd'" >&2; exit 64 ;;
esac
