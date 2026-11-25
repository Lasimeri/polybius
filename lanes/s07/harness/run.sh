#!/bin/sh
# Lane s07 harness runner: type-checks, lints and tests the lane s07 files with rustc and
# clippy-driver while the whole zc-shared build cannot be checked (see s07_harness.rs).
#   sh lanes/s07/harness/run.sh [check|clippy|test] [test filter]
# Needs `ZC_LANE=s07 ./x build -p zc-schema -p zc-json -p zc-regex -p zc-libs -p zc-rt
# -p zc-option-map -p ring` first (for the rlibs in target/s07/debug/deps).
set -eu
deps=/path/to/polybius-dev/target/s07/debug/deps
scratch=/path/to/scratch
src=/path/to/polybius-dev/Rust-Port/lanes/s07/harness/s07_harness.rs
mode=${1:-test}
[ $# -ge 1 ] && shift
pick() {
    ls -t "$deps"/lib"$1"-*.rlib | head -n 1
}
externs="--extern serde=$(pick serde) --extern serde_json=$(pick serde_json) --extern zc_schema=$(pick zc_schema) --extern zc_json=$(pick zc_json) --extern zc_regex=$(pick zc_regex) --extern zc_libs=$(pick zc_libs) --extern zc_rt=$(pick zc_rt) --extern zc_option_map=$(pick zc_option_map) --extern ring=$(pick ring) --extern libc=$(pick libc)"
case $mode in
    check)
        # shellcheck disable=SC2086
        rustc --edition 2024 --test --crate-name s07_harness --error-format=short -L "dependency=$deps" \
            $externs --emit=metadata -o "$scratch/s07-check.rmeta" "$src" 2>&1 || true
        ;;
    clippy)
        # shellcheck disable=SC2086
        clippy-driver --edition 2024 --test --crate-name s07_harness --error-format=short -L "dependency=$deps" \
            $externs --emit=metadata -o "$scratch/s07-clippy.rmeta" "$src" 2>&1 || true
        ;;
    test)
        # shellcheck disable=SC2086
        rustc --edition 2024 --test --crate-name s07_harness --error-format=short -L "dependency=$deps" \
            $externs -o "$scratch/s07-harness" "$src"
        "$scratch/s07-harness" "$@"
        ;;
    *)
        echo "usage: run.sh [check|clippy|test] [test filter]" >&2
        exit 64
        ;;
esac
