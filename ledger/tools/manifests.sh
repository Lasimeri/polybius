#!/bin/sh
# manifests.sh: writes the Cargo.toml of every ledger and foundation crate.
# Dependency edges between ported crates follow the measured TS package graph (ledger/crates.tsv);
# external crates come from the closed allowlist only. Coordinator tool: manifests are guard files.
# Usage: ledger/tools/manifests.sh    Self-check: every crate in ledger/crates.tsv gets a manifest.
set -eu
cd /path/to/polybius-dev/Rust-Port
gen() { # $1 crate, $2 description, $3 space-separated dependencies
    mkdir -p "crates/$1/src"
    {
        printf '[package]\nname = "%s"\ndescription = "%s"\n' "$1" "$2"
        printf 'version.workspace = true\nedition.workspace = true\nrust-version.workspace = true\n'
        printf 'license.workspace = true\npublish.workspace = true\nautobins = false\nautoexamples = false\nautobenches = false\n\n[dependencies]\n'
        for dep in $3; do
            case $dep in
                zc-*) printf '%s = { path = "../%s" }\n' "$dep" "$dep" ;;
                *) printf '%s.workspace = true\n' "$dep" ;;
            esac
        done
        printf '\n[lints]\nworkspace = true\n'
    } > "crates/$1/Cargo.toml"
}
F="zc-rt zc-json zc-schema zc-regex serde serde_json"
gen zc-rt "Threading and cancellation primitives for the port: cancel tokens, mailbox, clock, child processes." "libc"
gen zc-json "JSON helpers with JavaScript semantics: key order, number printing, UTF-16 lengths, ISO dates." "serde serde_json"
gen zc-regex "Regex wrapper with a documented JavaScript-versus-Rust dialect." "regex"
gen zc-schema "Schema combinators that validate values and emit JSON Schema from one definition (zod replacement)." "zc-json zc-regex serde serde_json"
gen zc-net "Hand-written HTTP/1.1 client and server, TLS, SSE, WebSocket, proxies." "zc-rt zc-json rustls rustls-pki-types webpki-roots ring libc serde_json"
gen zc-libs "Replacements for small npm helpers: diff, YAML subset, zip, ignore and glob, semver, cron, time zones, encodings, images." "zc-rt zc-regex zc-json miniz_oxide image libc serde_json"
gen zc-testkit "Test support: mock provider server, null implementations of every port, pty driver." "zc-rt zc-json zc-net libc serde_json"
gen zc-aisdk "Hand-written replacement of the Vercel AI SDK subset ZCodium uses: three wire APIs, stream parts, tools, retries." "zc-rt zc-json zc-schema zc-net serde serde_json"
gen zc-option-map "Port of @zcode/model-option-map." "$F"
gen zc-shared-types "Port of @zcode/shared-types." "serde serde_json"
gen zc-cua "Port of @zcode/zcode-cua (placeholder: Computer Use is unavailable in this build)." "zc-rt zc-json zc-libs serde serde_json"
gen zc-dwf "Types and host RPC for dynamic workflows; the engine itself stays JavaScript under bun." "$F"
gen zc-shared "Port of @zcode/shared." "$F zc-option-map zc-libs zc-net ring libc"
gen zc-contracts "Port of @zcode/contracts." "$F zc-shared"
gen zc-provider "Port of @zcode/provider." "$F zc-shared zc-option-map zc-net"
gen zc-provider-node "Port of @zcode/provider-node." "$F zc-shared zc-provider zc-libs zc-net ring"
gen zc-i18n "Port of @zcode/i18n." "$F zc-contracts"
gen zc-core "Port of @zcode/core: the agent runtime." "$F zc-shared zc-contracts zc-shared-types zc-dwf zc-cua zc-libs zc-net libc pulldown-cmark"
gen zc-adapters "Port of @zcode/adapters: model clients, storage, MCP, exec, fs, config." "$F zc-shared zc-contracts zc-option-map zc-provider zc-dwf zc-cua zc-libs zc-net rusqlite ring libc image miniz_oxide"
gen zc-bootstrap "Port of @zcode/bootstrap: composition root and the app-server protocol." "$F zc-shared zc-contracts zc-provider zc-provider-node zc-adapters zc-core zc-i18n zc-dwf zc-libs zc-net libc"
gen zc-tui "Port of @zcode/tui plus the terminal screens that replace the desktop UI." "$F zc-shared zc-contracts zc-i18n zc-term unicode-width unicode-segmentation libc"
gen zc-cli "Port of @zcode/cli." "$F zc-shared zc-contracts zc-shared-types zc-provider-node zc-adapters zc-core zc-i18n zc-bootstrap zc-tui zc-term zc-libs libc"
gen zc-rpc "Port of the three files of @zcode/rpc that are no glue between processes: events and disposables, the byte buffer, the value serialization." "$F"
gen zc-services "Port of the real features of @zcode/services." "$F zc-shared zc-provider zc-provider-node zc-libs zc-net zc-rpc zc-cua rusqlite libc"
gen zc-node-repl-host "Port of @zcode/node-repl-host: the MCP server node_repl that runs the model's JavaScript." "$F zc-shared zc-contracts zc-cua zc-libs zc-core"
# dev-dependencies (tests that span crates)
printf '\n[dev-dependencies]\nzc-term = { path = "../zc-term" }\n' >> crates/zc-testkit/Cargo.toml
printf '\n[dev-dependencies]\nzc-testkit = { path = "../zc-testkit" }\n' >> crates/zc-aisdk/Cargo.toml
printf '\n[dev-dependencies]\nzc-testkit = { path = "../zc-testkit" }\n' >> crates/zc-adapters/Cargo.toml
missing=$(cut -f1 ledger/crates.tsv | while IFS= read -r c; do [ -f "crates/$c/Cargo.toml" ] || echo "$c"; done)
[ -z "$missing" ] || { echo "MANIFEST CHECK FAILED: no manifest for: $missing" >&2; exit 1; }
echo "manifests: $(ls crates/*/Cargo.toml | wc -l) crates"
