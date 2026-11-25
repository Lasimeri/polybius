#!/bin/sh
# Lane s05 harness: type-checks, lints and tests the lane s05 files of zc-shared with rustc /
# clippy-driver while the files of other lanes that the whole crate imports are still one-line
# stubs (an unresolved import stops the whole zc-shared build before type checking).
# Usage: sh lanes/s05/harness/run.sh <shared|node> [test filter]
# Needs `ZC_LANE=s05 ./x build -p zc-schema -p zc-json -p zc-regex` first (for the rlibs).
set -eu
deps=/path/to/polybius-dev/target/s05/debug/deps
scratch=/path/to/scratch
here=/path/to/polybius-dev/Rust-Port/lanes/s05/harness
which=$1
shift
case $which in
    shared) src=$here/s05_shared_harness.rs; name=s05_shared_harness ;;
    node) src=$here/s05_node_harness.rs; name=s05_node_harness ;;
    *) echo "usage: run.sh <shared|node> [test filter]" >&2; exit 64 ;;
esac
pick() {
    ls -t "$deps"/lib"$1"-*.rlib | head -n 1
}
externs="--extern serde=$(pick serde) --extern serde_json=$(pick serde_json) --extern zc_schema=$(pick zc_schema) --extern zc_json=$(pick zc_json) --extern zc_regex=$(pick zc_regex)"
# shellcheck disable=SC2086
clippy-driver --edition 2024 --test --crate-name "$name" -D warnings -L "dependency=$deps" \
    $externs --emit=metadata -o "$scratch/$name-clippy.rmeta" "$src"
# shellcheck disable=SC2086
rustc --edition 2024 --test --crate-name "$name" -D warnings -L "dependency=$deps" \
    $externs -o "$scratch/$name" "$src"
"$scratch/$name" "$@"
