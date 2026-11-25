#!/bin/sh
# Lane s03 harness for zc-i18n: zc-contracts does not build as a whole while other lanes are
# mid-work (it needs zc-shared), so this compiles the real crates/zc-i18n/src/lib.rs with
# rustc and clippy-driver against a stand-in of the two zc_contracts::config enums it uses.
# Usage: sh lanes/s03/harness/run_i18n.sh [test filter]
# Needs `ZC_LANE=s03 ./x build -p zc-json -p zc-schema -p zc-regex -p zc-rt` first (rlibs).
set -eu
root=/path/to/polybius-dev
deps=$root/target/s03/debug/deps
scratch=/path/to/scratch
pick() {
    ls -t "$deps"/lib"$1"-*.rlib | head -n 1
}
serde=$(pick serde)
serde_json=$(pick serde_json)
zc_json=$(pick zc_json)
rustc --edition 2024 --crate-type rlib --crate-name zc_contracts -D warnings -L "dependency=$deps" \
    --extern "serde=$serde" -o "$scratch/libzc_contracts.rlib" \
    "$root/Rust-Port/lanes/s03/harness/zc_contracts_stub.rs"
externs="--extern serde=$serde --extern serde_json=$serde_json --extern zc_json=$zc_json --extern zc_contracts=$scratch/libzc_contracts.rlib"
src=$root/Rust-Port/crates/zc-i18n/src/lib.rs
# shellcheck disable=SC2086
clippy-driver --edition 2024 --test --crate-name zc_i18n -D warnings -L "dependency=$deps" \
    $externs --emit=metadata -o "$scratch/zc-i18n-clippy.rmeta" "$src"
# shellcheck disable=SC2086
rustc --edition 2024 --test --crate-name zc_i18n -D warnings -L "dependency=$deps" \
    $externs -o "$scratch/zc-i18n-harness" "$src"
"$scratch/zc-i18n-harness" "$@"
