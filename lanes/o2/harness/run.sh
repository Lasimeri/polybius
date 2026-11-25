#!/bin/sh
# Lane o2 harness: type-checks, lints and tests lane o2 files with rustc / clippy-driver while
# their imports from other lanes are still one-line stubs (an unresolved import stops the whole
# zc-shared build before type checking). Usage: sh lanes/o2/harness/run.sh [test filter]
# Needs `ZC_LANE=o2 ./x build -p zc-schema -p zc-json` first (for the rlibs).
set -eu
deps=/path/to/polybius-dev/target/o2/debug/deps
scratch=/path/to/scratch
src=/path/to/polybius-dev/Rust-Port/lanes/o2/harness/o2_harness.rs
pick() {
    ls -t "$deps"/lib"$1"-*.rlib | head -n 1
}
set -- "$@"
externs="--extern serde=$(pick serde) --extern serde_json=$(pick serde_json) --extern zc_schema=$(pick zc_schema) --extern zc_json=$(pick zc_json) --extern zc_regex=$(pick zc_regex)"
# shellcheck disable=SC2086
clippy-driver --edition 2024 --test --crate-name o2_harness -D warnings -L "dependency=$deps" \
    $externs --emit=metadata -o "$scratch/o2-clippy.rmeta" "$src"
# shellcheck disable=SC2086
rustc --edition 2024 --test --crate-name o2_harness -D warnings -L "dependency=$deps" \
    $externs -o "$scratch/o2-harness" "$src"
"$scratch/o2-harness" "$@"
