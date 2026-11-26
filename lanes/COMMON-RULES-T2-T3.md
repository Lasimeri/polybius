# Rules for lanes t2 and t3 (read all of it before the first edit)

You are one of two lane agents working at the same time in ONE shared tree:
`/path/to/polybius-dev/Rust-Port`. The other lane writes while you write.

## First steps

1. `cd /path/to/polybius-dev/Rust-Port && ./x claim <your-lane>` (binds you to your lane;
   the guard hook refuses every write before that).
2. Read `AGENTS.md` (hard rules), `docs/PORTING.md` (binding conventions), `lanes/t1/API.md` (the
   seams of the chat screen: tool registration, permission hook, panel, progress, tool row), then
   your own brief `lanes/<lane>/BRIEF.md`.

## Ownership

- You write ONLY the files listed in `/path/to/polybius-dev/guard-manifest/lanes/<lane>.files`
  and your notes directory `lanes/<lane>/`. The hook denies everything else.
- Never: any `Cargo.toml`, `Cargo.lock`, `build.rs`, `mod.rs`, `lib.rs`, `x`, `ledger/`, `guard/`,
  `vendor/`, `AGENTS.md`. No new dependency. Need one of these changed, or a change in a file of the
  other lane: write it into `lanes/<lane>/REQUESTS.md` and go on with something else.
- The other lane's half-written files can break the build for minutes. Wait and retry. Never repair a
  file you do not own.
- No `git commit`, `git push`, `git config`, `git checkout`, `git stash`, `git reset`: the coordinator
  commits. Read-only git (`status`, `diff`, `log`, `show`) is fine.

## Commands

- Build and test only through the wrapper, with your lane name:
  `ZC_LANE=<lane> ./x mine -p <crate>` (your diagnostics plus crate totals),
  `ZC_LANE=<lane> ./x clippy-mine -p <crate>`, `ZC_LANE=<lane> ./x fmt-mine`,
  `ZC_LANE=<lane> timeout 600 ./x test -p <crate>`. Your lane has its own target directory.
- Zero diagnostics in your files: warnings are errors here, clippy included.
- No Python, ever (awk, sed, sh, or a small C program run with tcc). No `/tmp` (scratch files go
  under `lanes/<lane>/scratch/` or beside the test executable). No `rm`. No network.
- NEVER contact the model server, its tunnel or port <model-port>, and never start `polybius chat` against a
  live model. Test with the scripted provider (`crates/polybius/tests/agent_loop.rs` shows how).

## Method

- One TypeScript file = one Rust file (`ledger/port.tsv` names the pairs; your Rust files already
  exist as one-line skeletons). The source of truth is
  `/path/to/polybius-dev/Source_Examples/ZCodium` (read-only, never modified).
- PIN EVERY EXPECTED VALUE BY RUNNING THE ORIGINAL, never by reasoning: write a probe script under
  `lanes/<lane>/`, run it with `./x js <script>` (bun, no network), paste its answers into the Rust
  test. Import the original from the reference build tree, which resolves `@zcode/contracts`:
  `/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/...` (same files as the
  source). Examples: `lanes/coord/bash_core_probe.ts`, `lanes/coord/edit_matchers_probe.ts`.
- Every text the model reads must equal the original byte for byte. Every tool definition sent to
  the model must equal the one in `/path/to/polybius-dev/ref/golden/req-001.json`
  (description and parameters; copy the pattern of
  `chat_tools::tests::the_read_definition_is_the_golden_one`).
- JavaScript semantics matter: string lengths and slices are UTF-16 code units; `trim` and `\s` use
  the JavaScript whitespace set (`zc_json::number::is_js_whitespace`); number printing through
  `zc_json::number::to_js_string` / `to_fixed`; regular expressions through `zc_regex::JsRegex`.
- A test never names a machine path. Derive it: `env!("CARGO_MANIFEST_DIR")`, the recording itself
  (see `golden_field` in `crates/zc-core/src/context/builder.rs`), or a scratch directory beside the
  test executable (`std::env::current_exe()`).
- No fake completeness: no `todo!()`, `unimplemented!()`, silent stubs. What is not ported is named
  in the file's module text and in `lanes/<lane>/STATUS.md`, with the reason.

## Traps that already cost hours here

- A backslash followed by `u` and four hex digits, typed into a tool parameter (Write, Edit, Bash
  heredoc), is decoded into the literal character before it reaches the file. Never type it. In
  Rust write `\u{2014}` (braces), in JavaScript `String.fromCodePoint(0x2014)`. After every file you
  write: `grep -nP '[^\x00-\x7F]' <file>` must print nothing unexpected.
- No emoji anywhere. No em dash and no en dash character anywhere (code, comments, notes, reports).
- Never print `handlers/generated/bash-command-registry.ts`: it is one line of 1.9 MB.
- zsh does not split `$VAR` into words; `grep` here is ugrep (use `-P` for Perl syntax).
- An awk or sed patch keyed on an exact source line silently does nothing after rustfmt re-wrapped
  that line: check that the inserted text is there.

## Order of work and reporting

- Visible first: each stage of your brief ends with something a user can see on the chat screen.
- After every stage update `lanes/<lane>/STATUS.md`: what works, what is not ported (with reason),
  decisions, deviations from the original.
- Your usage budget is shared with the other lane and the coordinator: read source in the pieces
  you need, do not dump whole trees.
- Stop and report when your brief says so. The report: what works on the screen, the exact checks
  you ran with their counts, what to type on a live model to see it, deviations, what you did not
  verify. The coordinator then verifies in a clean tree, tries it on the live model, installs it for
  the user, and sends you on.
