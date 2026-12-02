# Lane t4, second brief (2026-12-01): the port of the configuration

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t4/BRIEF.md` (its rules bind you), `lanes/t4/STATUS.md` (the accepted inventory, sections
1 to 15, pinned by the probes under `lanes/t4/`), `lanes/t3/API.md`, then this file. Bind the lane
with `./x claim t4` before the first edit; builds use `ZC_LANE=t4`.

## The coordinator's answers to the inventory's decisions (section 13)

1. Precedence: the original's layer order (defaults, user file, project files in discovery order,
   `ZCODE_*` variables, command line), with the screen's `POLYBIUS_*` variables placed just above
   `ZCODE_*`, and the screen's command line options last, so they win.
2. Writing: the screen writes one of the original's configuration files only on an explicit
   action of the user that the original also answers by writing (`/model`, `/effort`, `/locale`).
   Never at start, never on load, never as a side effect. In particular the port NEVER moves,
   renames or "adopts" the data root, never rewrites `config.json` for an old plugin id, and
   never creates the personal provider file by an import.
3. The object-replacement quirk is kept (a higher layer naming an object replaces the whole
   object; only `plugins`, `hooks` and `mcp.servers` merge), named in the module text, pinned by
   tests from the probe.
4. The model: the original's way. The screen reads the personal provider file where it exists.
   Where it does not, the legacy `provider` and `model` keys of `config.json` are imported IN
   MEMORY for the run (deviation from the original's one-time import that writes the file; see
   answer 2); the file is written only when the user saves a choice. `--base-url` and `--model`
   (and `POLYBIUS_BASE_URL`, `POLYBIUS_MODEL`, the built-in default URL of the build) stay as
   overrides: with them the screen behaves exactly as today, with no configuration needed.
5. What is sent to the model server. NEVER the original's identifying headers (`HTTP-Referer` of
   the z.ai site, `X-Title`, `X-ZCode-Agent`, the operating system, time zone, session and trace
   headers): this program does not present itself as that product and does not report the user's
   machine. Recorded deviation. Reasoning: for a model that comes from the configuration, the
   reasoning level and thinking fields are sent as the original sends them for that model
   declaration (pin the rule: which declaration fields decide it), with `/effort` ported; for the
   bare `--base-url` use without configuration nothing changes (no such fields unless the user
   sets a level). The output limit and the context window come from the model declaration where
   it has them, else the screen's present behaviour.
6. The 23 built-in provider templates are ported as DATA. No provider is ever contacted unless
   the user stored a key for it AND selected one of its models. No model-list download, no
   balance call, no marketplace, no update check, no login: none of the default contacts of
   section 11 is ported as an action. The two switches that enable such downloads in the
   original are read and answered with one notice that this build does not do it.
7. Instruction files: the original's files are read as the original reads them
   (`AGENTS.md` under the data root, then the nearest `AGENTS.md` of the project), IN ADDITION to
   the screen's home file (`~/CLAUDE.md` or `~/AGENTS.md`), which stays as it is, first. The
   lookup is lane t3's code: write the request.
8. Diagnostics are shown: each one as a notice row at start (the original only logs them).

Not decided yet, do not build: writing the data root's marker file. Pin in scratch what
`.zcodium-root.json` contains and when the original writes it, and report it; the coordinator
decides with the user (the original moves a data root without that marker aside at its own
start, which concerns a user who runs both programs).

## Work, in this order. Stop and report after part 2, or earlier at a finished piece.

1. The adapters in `crates/zc-adapters/src/config/`, whole: the schema with every key, type,
   default, legacy spelling and diagnostic of section 3; the file adapter, the project adapter
   (discovery from the nearest `.git` down to the working directory), the environment adapter
   (the 8 variables, 2 aliases, the renamed-variable helper, no range checks, as pinned), the
   merger with the quirk, the factory. Tests whose expected values are the probe's (the 68
   `createConfig` cases and the precedence cases), in scratch directories beside the test
   executable. JSON syntax error texts: say which engine's wording you reproduce and why.
2. `crates/polybius/src/chat_config.rs`: ONE loaded value for the screen (`ScreenConfig` or the
   name you choose), built from an injected home directory, working directory, environment and
   the screen's options; typed accessors for every key that has a consumer on the screen today
   or by a request of yours; the diagnostics as a list of notice texts; the model side: the
   provider declarations (personal file, the in-memory legacy import, the built-in templates as
   data) resolved to what the screen needs to talk to a server (base URL, key, model id, context
   window, output limit, reasoning rule), with `--base-url` / `--model` overriding. No network.
   Tests with scratch homes: the llama.cpp example of the inventory resolves to its endpoint; the
   overrides win; a missing key gives the original's failure text; a broken file gives its
   diagnostic and the defaults.
   Then the requests in `lanes/t4/REQUESTS.md`, self-contained (function, place, arguments, what
   the screen shows, the expected test), one per consumer:
   - lane t3: the screen starts from `ScreenConfig` (endpoint and model from the configuration
     when no override is given; `permission` defaults; `ui`; `features`; `modelStream`;
     `toolConcurrency`; `network` timeouts and proxy; the instruction files of answer 7; the
     diagnostics as notices; `/model`, `/effort`, `/locale` with their saves);
   - lane t2: `chat_mcp.rs` and `chat_store.rs` drop their own partial readers and take
     `mcp.servers`, `features.mcp`, `storage` from the one loaded value;
   - a table in STATUS.md: every key of the inventory with its consumer after these requests, or
     "no consumer: the feature does not exist on the screen" with the feature named.

## Rules that cost earlier agents time

- Scratch HOME only, 127.0.0.1 only, no real credential, as in the first brief. A probe refuses
  to run unless HOME is under `lanes/t4/scratch` (import `lanes/t4/guard.ts`).
- Your context is finite. Read files in parts, never dump a large file, a probe printout or a
  long build log into your context (count and sample), write `lanes/t4/STATUS.md` after every
  finished piece, and stop at a finished piece when your context has grown large.
- Never write an agent id, a session id or a request id into any file of the repository.
- Only your files and `lanes/t4/`. No commit, no push, no rack, no tunnel, no outside network, no
  `/tmp`, no `rm`, no Python, no terminal-UI crate, no new dependency, no manifest change, no
  change to build settings.

## Report format

What is built and tested with measured test counts, what is not and why, deviations from the
original with their reason, the requests, the key table. Plain sentences, exact numbers.
