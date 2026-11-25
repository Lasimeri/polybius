#!/bin/sh
# Lane q3 harness: type-checks, lints and tests zc-provider (and later zc-provider-node) with
# rustc / clippy-driver against a stand-in zc_shared (lanes/q3/harness/shared_stub.rs) while the
# real zc-shared does not compile. Outputs go to the q3 scratchpad.
# Usage: sh lanes/q3/harness/run.sh <provider|provider-node> [check|clippy|test] [test filter]
# Needs `ZC_LANE=q3 ./x build -p zc-schema -p zc-json -p zc-regex -p zc-rt -p zc-net
#   -p zc-option-map -p zc-libs` first (the rlibs).
set -eu
root=/path/to/polybius-dev
deps=$root/target/q3/debug/deps
scratch=/path/to/scratch/q3h
here=$root/Rust-Port/lanes/q3/harness
mkdir -p "$scratch"
pick() {
    ls -t "$deps"/lib"$1"-*.rlib | head -n 1
}
base="--extern serde=$(pick serde) --extern serde_json=$(pick serde_json) --extern zc_schema=$(pick zc_schema) --extern zc_json=$(pick zc_json) --extern zc_regex=$(pick zc_regex) --extern zc_rt=$(pick zc_rt)"
# shellcheck disable=SC2086
rustc --edition 2024 --crate-type rlib --crate-name zc_shared --cap-lints allow -L "dependency=$deps" \
    $base --extern zc_option_map=$(pick zc_option_map) -o "$scratch/libzc_shared.rlib" "$here/shared_stub.rs"
which=$1
mode=${2:-check}
[ $# -ge 2 ] && shift 2 || shift $#
externs="$base --extern zc_shared=$scratch/libzc_shared.rlib --extern zc_net=$(pick zc_net) --extern zc_option_map=$(pick zc_option_map) --extern zc_libs=$(pick zc_libs)"
case $which in
    provider) src=$root/Rust-Port/crates/zc-provider/src/lib.rs; name=zc_provider ;;
    provider-node)
        # shellcheck disable=SC2086
        rustc --edition 2024 --crate-type rlib --crate-name zc_provider --cap-lints allow -L "dependency=$deps" \
            $externs -o "$scratch/libzc_provider.rlib" "$root/Rust-Port/crates/zc-provider/src/lib.rs"
        externs="$externs --extern zc_provider=$scratch/libzc_provider.rlib --extern ring=$(pick ring)"
        src=$root/Rust-Port/crates/zc-provider-node/src/lib.rs; name=zc_provider_node ;;
    *) echo "usage: run.sh <provider|provider-node> [check|clippy|test]" >&2; exit 64 ;;
esac
lints="-D warnings -W clippy::all"
case $mode in
    check)
        # shellcheck disable=SC2086
        rustc --edition 2024 --test --crate-name "$name" -D warnings -L "dependency=$deps" $externs \
            --emit=metadata -o "$scratch/$name-check.rmeta" "$src" 2>&1 | grep -E "^(error|warning)|^  *--> " | head -400 ;;
    clippy)
        # shellcheck disable=SC2086
        clippy-driver --edition 2024 --test --crate-name "$name" $lints -L "dependency=$deps" $externs \
            --emit=metadata -o "$scratch/$name-clippy.rmeta" "$src" 2>&1 | grep -E "^(error|warning)|^  *--> " | head -400 ;;
    test)
        # shellcheck disable=SC2086
        rustc --edition 2024 --test --crate-name "$name" -L "dependency=$deps" $externs \
            -o "$scratch/$name-test" "$src" && "$scratch/$name-test" "$@" ;;
esac
