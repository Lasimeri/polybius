#!/bin/sh
# Runs one test of a built test binary many times and counts the outcomes.
#   sh lanes/t18/race_loop.sh BINARY TEST RUNS AT_ONCE
# BINARY is the path that `./x test` prints after "Running unittests"; TEST is a part of the test's
# name that no other test has. One line per outcome: passed, FAILED (with the step the assertion
# names), or NOT ONE TEST (the name fits none or several).
set -eu
if [ "$1" = --one ]; then
    rc=0
    out=$("$2" "$3" --nocapture 2>&1) || rc=$?
    if [ "$rc" -ne 0 ]; then
        step=$(printf '%s\n' "$out" | grep -o -m 1 'failed: .*') || step='(no step named)'
        echo "FAILED $step"
    elif printf '%s\n' "$out" | grep -q '^test result: ok. 1 passed'; then
        echo passed
    else
        echo "NOT ONE TEST"
    fi
    exit 0
fi
root=$(cd "$(dirname "$0")/../.." && pwd)
export HOME="$root/lanes/t18/scratch/home" ZC_REF_REQUIRED=1
[ -d "$HOME" ] || { echo "race_loop: no scratch home" >&2; exit 78; }
script="$root/lanes/t18/race_loop.sh"
cd "$root/crates/zc-tui"
echo "$3 runs, $4 at once:"
seq "$3" | xargs -P "$4" -I '{}' sh "$script" --one "$1" "$2" | sort | uniq -c
