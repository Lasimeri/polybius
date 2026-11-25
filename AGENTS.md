# polybius (Rust port of ZCodium): rules for every agent and every human

## Hard rules (mechanically enforced, see guard/README.md)

1. NO terminal-UI or terminal-backend crate, ever, in any form. The names and prefixes are in
   guard/banned.txt. The terminal interface is hand-written in `crates/zc-term` on std + libc.
2. The dependency set is closed: guard/allow.txt. Nobody adds, updates, renames, patches or
   vendors a crate. A dependency request goes into `REQUESTS.md` in your worktree.
3. Guard files are changed by the coordinator only: every `Cargo.toml`, `Cargo.lock`, every
   `build.rs`, `.cargo/`, `vendor/`, `guard/`, `ledger/`, `x`, `AGENTS.md`.
4. All cargo calls go through `./x` (`./x build -p <crate>`, `./x test -p <crate>`, `./x clippy -p <crate>`).
5. A lane writes only the files it owns in the port ledger, in its own worktree, on its own branch.
   Nobody but the coordinator touches `main`.
6. No Python. No `/tmp`. No `rm -r`. No network. No access to the GPU rack or its tunnel. No push.
7. No fake completeness: no `todo!()`, `unimplemented!()` or empty stubs in files you own. What
   you could not port is reported, with the reason.

## Conventions

`docs/PORTING.md` is binding for all ported code (threading, cancellation, errors, serde, naming, tests).

## Source of truth

The TypeScript reference is `/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium` (read-only, never modified).
Indexes and catalogues are in `/media/1TB-NVMe/zcode-TUI_RustPort/index/`.
