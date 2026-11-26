# polybius

A Rust port of [ZCodium](https://github.com/ZCodium-project/ZCodium) (itself a fork of ZCode), an AI coding agent, as one program with a hand-written terminal interface.

**Status: work in progress. What runs today is a chat screen that talks to one model; the agent itself (turn loop, tools, permissions, sessions) is not ported yet.**

**The first porting wave is in:** the shared types and wire schemas, the contracts, the provider configuration and the string tables are ported, and the whole workspace builds. On 2026-11-25 `cargo clippy --workspace --all-targets` was clean and `cargo test --workspace` gave 2,607 passed, 0 failed, 2 ignored.

## The chat screen

```
cargo run --offline --locked -p polybius -- chat --base-url http://127.0.0.1:8080/v1
```

`polybius chat` is a terminal chat with one model over the OpenAI chat-completions wire format (a local llama.cpp server, for example), drawn with the hand-written terminal engine in the layout of the original TUI. It is the model alone: no tools and no saved sessions yet.

- Streaming answers as markdown, thinking as rows that fold and unfold (F3 for all, a click for one).
- Live numbers: tokens and tokens per second while generating, prompt speed, context use. With a llama.cpp server it reads the server's own timings.
- `/` at the start of a message opens the command list: up and down select, tab fills, enter runs.
- Without `--system`, the text of `~/CLAUDE.md` or `~/AGENTS.md` is the system prompt.
- `polybius chat --check` asks the endpoint for its models and prints them, without opening the screen.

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
| `crates/zc-shared` | ported: shared types, settings, both versions of the app-server wire protocol schemas |
| `crates/zc-contracts` | ported: port traits, events and their reducer, tool input shapes, stored message shapes |
| `crates/zc-provider`, `zc-provider-node`, `zc-i18n` | ported: provider configuration and registry, built-in provider cache, string tables |
| `crates/zc-aisdk` | replacement of the AI SDK subset the model adapters call: language model interface, OpenAI-compatible chat provider, the text stream loop, tools, retries; the Anthropic and OpenAI responses providers are still to come |
| `crates/polybius` | the binary: the chat screen (`chat*.rs`) and three verification commands |
| `crates/zc-adapters`, `zc-core`, `zc-bootstrap`, `zc-cli`, `zc-tui`, `zc-dwf`, `zc-services` | generated skeleton: one empty Rust module per TypeScript file still to port |
| `lanes/` | working notes of the porting lanes (status, decisions, requests, scripts that pin values against the original) |

The port is driven by a ledger (`ledger/port.tsv`): one row per TypeScript file with its Rust path, measured from the import graph of the original.

## Rules of this repository

- No terminal-UI or terminal-backend crate, in any form. The terminal interface is written by hand on std and libc. This is enforced mechanically; see `guard/README.md`.
- The dependency set is a closed, vendored allowlist (`guard/allow.txt`, sources under `vendor/`). Builds are offline.
- Conventions for ported code are in `docs/PORTING.md`.

## Building

Rust 1.99 or newer.

```
cargo build --offline --locked
cargo test --offline --locked --workspace
```

The `x` script, the files under `guard/` and `ledger/tools/`, and the scripts under `lanes/` are development tooling tied to the machine the port is developed on. In the published copy their machine-specific paths are replaced by placeholders (`/path/to/polybius-dev` and similar), so they do not run as published; none of them is needed for a build.

## Licence

Code translated from upstream ZCode is under the Apache License 2.0 (`LICENSE-APACHE`, notices in `NOTICE.md`). Code translated from ZCodium's own changes and the code written for this port are under the MIT License (`LICENSE`). See `NOTICE-PORT.md`. Vendored crates keep their own licences.
