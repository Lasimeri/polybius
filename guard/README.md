# The guard: no terminal-UI crate can enter this repository

Rule: no terminal-UI or terminal-backend crate, ever (names and prefixes: `banned.txt`). The
dependency set is the closed list `allow.txt`.

| Layer | Mechanism | Where |
|---|---|---|
| 0 | The rule as text | `AGENTS.md`, every lane brief |
| 1 | Closed supply: vendored sources, source replacement, offline, private cargo home | `.cargo/config.toml`, `vendor/`, `x` |
| 2 | The build refuses any lock file outside the allowlist | `lockcheck.rs`, included by the build scripts of `zc-term` and `polybius` |
| 3 | Claude Code `PreToolUse` hook denies banned names and lane writes to guard files | `hook/rustport-guard.c`, installed as `~/.claude/hooks/rustport-guard` |
| 4 | Git hooks refuse banned names, guard-file commits and moves of `main` without the merge token | `git-hooks/`, installed in `.git/hooks` |
| 5 | Coordinator gate before every merge, against a manifest kept outside the repo | `gate.sh`, manifest in `/media/1TB-NVMe/zcode-TUI_RustPort/guard-manifest/` |

Caller classes of layer 3: a subagent call (it carries `agent_id`) is a lane agent. It binds itself to
a lane with `./x claim <lane>` (first claim wins) and from then on writes only the files listed in
`guard-manifest/lanes/<lane>.files` and its notes directory `lanes/<lane>/`, with the Write and
Edit tools only; its shell commands may not change files or git state. The coordinator is a main Claude Code session while
`guard-manifest/coordinator.token` exists; every subagent call carries `agent_id` and is a lane.
The banned-name rule binds the coordinator too.

Layer 4's merge token (`guard-manifest/merge.token`) exists only for the seconds of a coordinator
commit on `main`.

Changing a guard file: edit it in the main worktree, commit with the merge token, run
`guard/gate.sh --pin`, record the reason in `CHANGES.md`.
