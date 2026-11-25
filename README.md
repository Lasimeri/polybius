# polybius

A Rust port of [ZCodium](https://github.com/ZCodium-project/ZCodium) (itself a fork of ZCode), an AI coding agent, as one program with a hand-written terminal interface.

**Status: work in progress. The foundation crates exist and are tested; the agent itself (turn loop, tools, CLI, chat screen) is not ported yet, so there is nothing to use.**

**This snapshot is taken in the middle of the first porting wave.** The crates `zc-shared`, `zc-contracts`, `zc-provider`, `zc-provider-node` and `zc-i18n` are partly written and do not compile yet, so a build of the whole workspace fails. The twelve packages named under "Building" compile, and their tests pass (1,248 passed, 0 failed, 1 ignored on 2026-11-25).

## What is here

| Part | State |
|---|---|
| `crates/zc-rt` | threads, cancellation tokens, clocks, mailbox, child processes, signals, pty |
| `crates/zc-json`, `crates/zc-regex` | JSON and regular expressions with JavaScript semantics |
| `crates/zc-schema` | runtime schemas that validate values and emit JSON Schema (replaces zod) |
| `crates/zc-term` | terminal engine: raw mode, cell grid, diffed output, input decoder, layout, widgets, markdown |
| `crates/zc-net` | HTTP/1.1 client and small server, TLS, server-sent events, WebSocket, proxies |
| `crates/zc-libs` | diff, YAML, TOML, semver, cron, time zones, zip, glob, ignore rules, encodings, images |
| `crates/zc-option-map`, `zc-shared-types`, `zc-cua` | the first three packages ported from TypeScript |
| `crates/zc-testkit` | pty driver, terminal screen model, golden files |
| `crates/zc-shared`, `zc-contracts`, `zc-provider`, `zc-provider-node`, `zc-i18n` | first porting wave, in progress: partly written, not compiling yet |
| the other `crates/zc-*` | generated skeleton: one empty Rust module per TypeScript file still to port |
| `lanes/` | working notes of the porting lanes (status, decisions, requests, scripts that pin values against the original) |

The port is driven by a ledger (`ledger/port.tsv`): one row per TypeScript file with its Rust path, measured from the import graph of the original.

## Rules of this repository

- No terminal-UI or terminal-backend crate, in any form. The terminal interface is written by hand on std and libc. This is enforced mechanically; see `guard/README.md`.
- The dependency set is a closed, vendored allowlist (`guard/allow.txt`, sources under `vendor/`). Builds are offline.
- Conventions for ported code are in `docs/PORTING.md`.

## Building

Rust 1.99 or newer.

```
cargo test --offline --locked -p zc-rt -p zc-json -p zc-regex -p zc-schema -p zc-term -p zc-net \
    -p zc-libs -p zc-testkit -p zc-option-map -p zc-shared-types -p zc-cua -p polybius
```

The `x` script, the files under `guard/` and `ledger/tools/`, and the scripts under `lanes/` are development tooling tied to the machine the port is developed on. In the published copy their machine-specific paths are replaced by placeholders (`/path/to/polybius-dev` and similar), so they do not run as published; none of them is needed for a build.

## Licence

Code translated from upstream ZCode is under the Apache License 2.0 (`LICENSE-APACHE`, notices in `NOTICE.md`). Code translated from ZCodium's own changes and the code written for this port are under the MIT License (`LICENSE`). See `NOTICE-PORT.md`. Vendored crates keep their own licences.
