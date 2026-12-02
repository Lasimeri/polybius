# Lane t4 STATUS: the configuration of the original (part 1, the inventory)

State: BRIEF-2 part 1 (the adapters) DONE, section 16. BRIEF-3 part 1 (chat_config.rs, the
legacy import in zc-bootstrap, R-PROF-1, requests, key table) DONE, section 18; probe
`lanes/t4/model_side_probe.ts`. BRIEF-3 part 2 (runtime/methods/config.rs) NOT STARTED.
Sections 1 to 15 are the accepted inventory.
Original read: `apps/zcode-cli/packages/adapters/src/config/` (7 files), contracts `config/index.ts`
(DefaultRuntimeConfig), `cli/src/arguments.ts`, `cli/src/run.ts`, `cli/src/env.ts`,
`packages/shared/src/env-names.ts`.
Probe runs: see each section ("pinned by").
Network: every probe runs under `./x js` (netjail, localhost only); denials are logged in
`ref/netjail-deny-lanes.log` (86 lines before this lane's first probe).

## 1. Sources (overview)

| # | Source | Found how | Format | Written by |
|---|--------|-----------|--------|------------|
| S1 | user file `~/.zcodium/cli/config.json` | `getDefaultConfigPath()` = `resolvePath("~/.zcodium/cli")` + `config.json` | JSON (`JSON.parse`, no comments) | the user; the program rewrites it for plugin id migration (`persistPluginConfigMigration`) and for `/locale`, `/plugins` (file-config.adapter.ts update* functions) |
| S2 | project files `zcode.json`, `.zcode/config.json` | `discoverWorkspaceHookConfigPaths` from the nearest `.git` above the working directory down to it | JSON | the user |
| S3 | `ZCODE_*` environment (config part) | `parseEnvConfig(env)` | strings | the user |
| S4 | CLI overrides | `createConfig({cliOverrides: createConfigCliOverrides(options)})` (bootstrap app/app-config-options.ts) | RuntimeConfigPatch | `--mode` -> permission.mode, `--disallowed-tools` -> permission.disallowedTools, `runtimeConfig.toolAllowlist` (no CLI option) -> permission.allowedTools, `--locale` -> ui.locale |
| S6 | personal provider file `~/.zcodium/v2/provider_config.json` | `ZCODE_PERSONAL_PROVIDER_CONFIG_FILE` or `<data base>/.zcodium/v2/` | JSON, schemaVersion 1 | the program (legacy import, `/model`, `/effort`); the desktop app |
| S7 | built-in provider file `zcode-builtin.json` | bundled (2a.1) | JSON | shipped |
| S8 | database `local_setting` rows | session database | SQLite | `/mode`, approval grants |
| S9 | instruction files, agent and skill directories, plugins, `.env`, credentials | sections 1b, 9 | various | the user, the program |
| S5 | DefaultRuntimeConfig | contracts config/index.ts | code | n/a |

## 1b. Files the original touches at start, pinned by strace (P0)

Probe P0: `env -i HOME=$PWD/lanes/t4/scratch/cli0/home PATH=$PATH TERM=dumb strace -f -e
trace=<file calls> -o lanes/t4/scratch/cli0/strace-prompt-nomodel.txt ./x js --preload
./lanes/t3/sea_stub.ts lanes/t4/cli_main_probe.ts --cwd <S>/ws/sub --prompt hi` (the ORIGINAL
cli/src/main.ts, behind lanes/t4/guard.ts), summarized by `tcc -run lanes/t4/stracesum.c <log>
<S>` (12,835 lines, 88 distinct paths under the scratch root). Answer: `Error: Model creation
failed (traceId: <masked>)`, exit 0 of the pipe. Netjail log: 0 new denials (no connection
attempted). `--help` alone already creates `~/.zcodium/.zcodium-root.json`.

| Path (HOME = ~, workspace = W, walk = every directory from the nearest `.git` above W, or from `/` when none, down to W) | What the original does |
|---|---|
| `~/.zcodium/.zcodium-root.json` | data root marker; created by `initializeDataRootNonInteractive` even for `--help` |
| `~/.zcodium/cli/config.json` | user config file S1 (access, open) |
| `<walk>/zcode.json`, `<walk>/.zcode/config.json` | project files S2; with no `.git` above W the walk started at `/`: `/zcode.json` ... `W/.zcode/config.json` (pinned: the scratch run found the Rust-Port repository's `.git` and walked from there) |
| `<every dir from W up to />/.env` | dotenv lookup (`findDotenv`, nearest `.env` wins, `override: false`), read on a `--prompt` run |
| `~/.zcodium/agents`, `W/.zcode/agents` | user and project agent profile directories (W only, no walk) |
| `~/.zcodium/cli/db/db.sqlite` (+ `-wal`, `-shm`, `-journal`) | session database (`storage.sessionDbPath`) |
| `~/.zcodium/cli/log/zcode-YYYY-MM-DD.jsonl` | JSONL log (`logging.*`, `ZCODE_LOG_DIR`) |
| `~/.zcodium/cli/exec/shell-snapshots` | Bash shell init snapshots |
| `~/.zcodium/cli/plugins/{installed_plugins.json, marketplaces/zcode-plugins-official/{bundled-marketplace,cdn-marketplace,marketplace}.json, cache/<market>/<plugin>/<ver>/..., data/<plugin>@<market>}` | plugin inventory; the bundled official plugins are SEEDED into the cache on every start (9 of 15 directories created: android-emulator, computer-use, image-search, ios-simulator, plugin-creator, restore-legacy-sessions, skill-creator, visualize, zcode-guide) |
| `~/.zcodium/v2/provider_config.json` (+ `.lock/owner-*.json`) | personal provider configuration (model side) |
| `~/.zcodium/v2/credentials.json` | shared credential store (keys and tokens) |
| `~/.zcodium/v2/agents-state.json` | agent state |
| PATH lookups of `zsh`, `env` | Bash shell selection |

## 1c. Data root ownership (pinned P1)

`main.ts` calls `initializeDataRootNonInteractive({createdBy: "cli", action:
resolveDataRootActionFromEnv()})` before anything else. Pinned (P1 case no-marker-dir-moved): a
`~/.zcodium` that exists WITHOUT `~/.zcodium/.zcodium-root.json` is MOVED ASIDE to
`~/.zcodium.unowned-YYYYMMDD-HHMMSS/` (the user's `cli/config.json` went with it) and a fresh
`~/.zcodium` with the marker is created; the run then had no model ("Model creation failed").
Variable: `ZCODIUM_DATA_ROOT_ACTION` (consumer `resolveDataRootActionFromEnv`, @zcode/services;
values not yet pinned). The port must never do this to the user's real directory.

## 2. The model side, pinned end to end (P1)

Probe P1: `env -i HOME=$PWD/lanes/t4/scratch/e2e-home PATH=$PATH TERM=dumb ./x js
lanes/t4/model_e2e_probe.ts` (printout lanes/t4/scratch/e2e-out/1796161679782.txt, 7 cases): per
case a fresh scratch HOME, `zcode --version` (creates the marker), the user's
`~/.zcodium/cli/config.json`, then the ORIGINAL `zcode --cwd <ws with .git> --prompt hi` against
the stand-in `lanes/t4/standin_openai.ts` (127.0.0.1, logs every request's shape, Authorization
reduced to scheme and length). Netjail: 0 denials over the whole run.

### 2a. How the original gets from configuration to a model (pinned)

1. CLI `prepareCliProviderRuntimeEnv` (cli/src/provider-runtime-env.ts) sets two paths, unless
   both variables are given: `ZCODE_BUILTIN_PROVIDER_CONFIG_FILE` (default: the bundled
   `zcode-builtin.json`: SEA asset `zcode-provider/zcode-builtin.json` materialized under
   `<data base>/.zcodium/v2`, else `<entry dir>/provider/zcode-builtin.json`, else
   `<entry dir>/../../../../../config/provider/zcode-builtin.json`) and
   `ZCODE_PERSONAL_PROVIDER_CONFIG_FILE` (default `<data base>/.zcodium/v2/provider_config.json`);
   `<data base>` = `ZCODIUM_DATA_BASE_DIR` / legacy `ZCODE_DATA_BASE_DIR`, else `homedir()`. Only
   for commands that need a model (none, `tui`, `app-server`, `agent-server`, `login`, `logout`,
   `--prompt`, `--target`; never with `-h`/`-v`). One given without the other: error
   "ZCode Built-in 与 Personal Provider Config 路径必须同时提供" (resolveNodeProviderRuntimePaths).
2. `startProcessProviderRegistryRuntime(env, {standalone: {...}})` (bootstrap
   app/process-provider-registry-runtime.ts): `NodeProviderRegistryRuntime` (provider-node) over
   the built-in file, the personal file, the account source and the credential store
   `~/.zcodium/v2/credentials.json` (`createSharedZCodeCredentialStore`); `importLegacy` =
   `readLegacyCliPersonalProviderConfig` of `~/.zcodium/cli/config.json`.
3. LEGACY IMPORT (pinned): runs when the personal file does not exist, ONCE. Case
   legacy-again-other-model: the user file changed to `model: "local/m2"` on the same HOME, the
   personal file kept m1 and the request went to m1. Input keys of the user config file (they
   pass the config schema as unknown keys, `.passthrough()`): `provider.<id>` = `{kind:
   "anthropic"|"openai"|"openai-compatible", name?, options?: {apiKey?, baseURL?, apiKeyRequired?,
   headers?}, headers?, models?: {<key>: {id?, name?, limit?: {context?, output?}, contextWindow?,
   maxOutputTokens?, options?: {max_tokens?}, deleted?, ...}}, source?}`; `model` = `"provider/model"`
   or `{main?, lite?}` (`small_model` is refused by `z.never()`). Mapping:
   kind anthropic -> api type `anthropic-messages`, openai -> `openai-responses`,
   openai-compatible or none -> `openai-chat-completions`; `builtin:bigmodel` / `builtin:zai`
   only carry an apiKey onto the built-in template; other `builtin:*`, `account:*` and a
   `source` other than `custom` are skipped; `builtin:zapi` as the main model is dropped.
4. `configuredDefaultModelSelection` = `NodeModelSelectionConfigRepository.read()` =
   `defaultModelSelection` of the personal file; `resolveInitialModelSelection({configuredDefault,
   registry})` picks the session model (runtime-config.ts `resolveInitialRegistrySelection`).
   There is NO `--model` option and no `model` key in the runtime config.

### 2b. The personal provider file the import wrote (pinned, secrets as lengths)

```
{"schemaVersion":1,"config":{
 "providerConfigRules":{"providerRules":[{"providerId":"local","providerName":"Local llama",
   "config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"<26 chars>"},
   "api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:<port>/v1"},
   "personalModelIds":["m1"],"modelOrder":["m1"]}}]},
 "modelConfigRules":{"providerModelRules":[{"modelId":"m1","config":{"properties":
   {"contextWindow":32768},"optionSpecs":{"maxOutputTokens":{"max":4096}}},"providerId":"local"}],
   "manualProviderModelRules":[]},
 "defaultModelSelection":{"providerId":"local","modelId":"m1"}}}
```
The API KEY IS STORED IN PLAIN TEXT in `~/.zcodium/v2/provider_config.json` (`access.apiKey`).

### 2c. The request the original sent (pinned, case legacy-provider)

POST `<baseUrl>/chat/completions`; body keys in order: `model` ("m1"), `messages` (system
10,296 chars, then four user messages 4,353 / 305 / 985 / 2 chars: three context messages and
the prompt "hi"), `tools` (17: Agent, AskUserQuestion, Bash, Edit, EnterPlanMode, ExitPlanMode,
Read, Skill, TaskOutput, TaskStop, TodoRead, TodoWrite, WebFetch, Write, SendMessage,
ReadSessionContext, ReplyToChannel), `tool_choice` "auto", `stream` true, `stream_options`
`{"include_usage":true}`, `thinking` `{"type":"enabled"}`, `enable_thinking` true,
`reasoning_effort` "high", `reasoning` `{"effort":"high"}`, `max_completion_tokens` 4096 (=
`limit.output`; 32000 when the model has no output limit, case legacy-again first run).
The context window (32768) is NOT sent; it feeds compaction. Headers: `authorization: Bearer
<key>`, `http-referer: https://zcode.z.ai`, `user-agent: ZCode/<version> ai-sdk/provider-utils/4.0.39
runtime/bun/<v>`, `x-title: Z Code@cli`, `x-zcode-agent: glm`, `x-zcode-app-version`,
`x-release-channel: production`, `x-client-language`, `x-client-timezone`, `x-os-category`,
`x-os-version`, `x-platform`, `x-query-id`, `x-request-id`, `x-session-id`, `x-zcode-trace-id`,
`x-zcode-query-source: main_turn`, `x-zcode-session-type: main` (model-config.ts
`buildCliZCodeSourceHeaders` + runtime-platform-headers). No GET /models, no title request on
`--prompt`.
- kind `openai`: POST `<baseUrl>/responses`, body `model, input, tools, tool_choice, stream,
  reasoning {effort: high}, max_output_tokens 4096` (the stand-in does not speak it: exit 1).
- NO KEY: `options` without `apiKey` imports as `access: {type: "api-key"}` without a key and
  the run fails "Model creation failed"; `apiKeyRequired: false` makes the importer refuse the
  provider (UnsupportedLegacyCliProviderConfigError, swallowed: nothing imported, same failure).

### 2d. What a user with one llama.cpp server on 127.0.0.1 writes (pinned)

`~/.zcodium/cli/config.json` BEFORE the first run of the original (afterwards the personal file
rules; edit that one):
```
{"provider":{"local":{"kind":"openai-compatible","options":{"baseURL":"http://127.0.0.1:8080/v1",
  "apiKey":"any-non-empty-text"},"models":{"m1":{"limit":{"context":32768,"output":4096}}}}},
 "model":"local/m1"}
```
A non-empty apiKey is required even when the server checks none.

## 3. Keys of the config files S1 and S2 (pinned P2)

Probe P2: `env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js
lanes/t4/config_probe.ts` (68 cases, printout lanes/t4/scratch/config-out/1796161812992.txt,
183 lines): the original `createConfig` over scratch files. Schema: adapters
`config/schema.ts` `ZCodeConfigFileSchema` (zod, top level `.passthrough()`: unknown top-level
keys such as `model`, `provider`, `theme`, `foo` are accepted and ignored, case
wrong-top.unknown-keys). Effective values: `ConfigPortImpl.getAll()` (config/index.ts).
Consumers named as file:function of the original. "Screen today" = `polybius chat` now.

| Key | Type / validation | Default | Consumer in the original | Screen today |
|---|---|---|---|---|
| `$schema` | string | none | ignored | ignores |
| `modelStream.idleTimeoutMs` | number > 0 | `DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS` (contracts) | model stream idle timeout (adapters/model) | ignores (own stream handling) |
| `permission.mode` | `plan`/`build`/`edit`/`yolo`/`guarded`/`auto` (`auto` accepted by the file, refused by `--mode`) | `build` | runtime-config.ts `mode` (after `--mode` and the persisted mode of the session store) | `--mode`, `POLYBIUS_MODE`, per-project store row; ignores the key |
| `permission.allowedTools` | string[] | [] | permission service (allowlist); `createConfigCliOverrides` from `runtimeConfig.toolAllowlist` | ignores |
| `permission.disallowedTools` | string[] | [] | permission service; filled by `--disallowed-tools` | ignores (no option) |
| `permission.autoApproveHighRisk` | boolean | false | permission service (auto mode) | ignores |
| `permission.allowMediumRiskInAuto` | boolean | false | permission service (auto mode) | ignores |
| `storage.dir` | string, min 1 | `~/.zcodium` | `resolveWorkspaceStorageDir` (env > last project file > user/default), storage roots | ignores |
| `storage.sessionDbPath` | string, min 1 | `~/.zcodium/cli/db/db.sqlite` | session database path (`getSessionDbPath`) | READ by lane t2's `chat_store::session_db_path` (user + project files + env, pinned by t2) |
| `network.httpProxy` | string, min 1 | none | AI SDK network config (model-config.ts `normalizeAiSdkNetworkConfig`) | ignores |
| `network.noProxy` | string, min 1 | none | same | ignores |
| `network.caCertFile` | string, min 1 | none | same | ignores |
| `network.timeout` | number > 0 | 180000 | HTTP timeout of model requests | ignores |
| `features.compact` | boolean | true | context compaction switch | ignores (own `/auto-compact`, per-project row) |
| `features.rewind` | boolean | true | checkpoints / `/rewind` switch | ignores |
| `features.subagent` | boolean | true | runtime-config.ts `subagents.enabled` | ignores |
| `features.memory` | boolean | true | runtime-config.ts `memory.enabled` (ZCodium's own memory) | ignores (XKS memory instead: `--no-memory`, `POLYBIUS_MEMORY`) |
| `features.skill` | boolean | true | skills feature switch | ignores |
| `features.mcp` | boolean | true | runtime-config.ts `mcp.enabled` | READ by lane t2's `chat_mcp` |
| `features.<other>` | unknown keys inside `features` are dropped silently (case wrong-features.unknown) | | | |
| `memory.use` | boolean | true | runtime-config.ts `memory.use` | ignores |
| `mcp.servers.<name>` | stdio `{type, command, args?, cwd?, env?}`, http/sse `{type, url, headers?, oauth?}`, all `{alwaysLoad?, protocolVersion? auto/legacy/2026-07-28, enabled?, timeoutMs?}`, strict | {} | runtime-config.ts `configuredMcpServers` | READ by `chat_mcp` (lane t2) |
| `plugins.enabled` | boolean | true | plugin loading | no plugins |
| `plugins.dirs` | string[] | [] | plugin roots | no plugins |
| `plugins.enabledPlugins.<id>` | boolean | {} | plugin enablement | no plugins |
| `plugins.extraKnownMarketplaces.<id>` | `{source: url/github/git/npm/file/directory ...}` strict; USER FILE ONLY (dropped from project files by mergeConfigs) | {} | marketplaces | no plugins |
| `plugins.options.<id>.<k>` | string/number/boolean | {} | plugin options | no plugins |
| `plugins.suppressedBuiltins` | string[] | [] | built-in plugin suppression | no plugins |
| `skills.enabled` | boolean | true | skills | none |
| `skills.includeInstructions` | boolean | true | skills in the prompt | none |
| `skills.metadataBudget` | number > 0 | 20000 | runtime-config.ts `skillMetadataBudget` | none |
| `skills.roots` | string[] | [] | extra skill roots | none |
| `skills["<absolute path>"]` | `{enable?: boolean}` (keys starting `/`, `\` or `X:\`) -> `skillOverrides` | | skill toggles written by the desktop settings | none |
| `skill.<abs path>` | `{enable?}` passthrough -> `skillOverrides` (merged with the plural form) | {} | skill availability | none |
| `command.<abs path>` | `{enable?}` -> `commandOverrides` | {} | custom command availability | none |
| `logging.level` | debug/info/warn/error | info | JSONL logger | ignores |
| `logging.format` | text/json | text | JSONL logger | ignores |
| `ui.locale` | auto/en-US/zh-CN/fa-IR | en-US | `resolveEffectiveConfigResult`; `auto` detects from env/Intl | ignores (English only) |
| `ui.theme` | auto/dark/light | auto | TUI theme | ignores |
| `toolConcurrency.maxConcurrency` | number > 0 | 10 | runtime-config.ts `toolConcurrency` | ignores |
| `modelAnomalyGuard.toolCallWarningThreshold` | int > 0 | none | anomaly guard | none |
| `modelAnomalyGuard.repeatedToolCallWarningThreshold` | int > 0 | 3 | anomaly guard | none |
| `modelAnomalyGuard.maxBudgetWarningsPerTurn` | int >= 0 | 3 | anomaly guard | none |
| `hooks.enabled` / `timeoutMs` / `maxOutputBytes` / `events.<SessionStart, UserPromptSubmit, PreToolUse, PermissionRequest, PostToolUse, PostToolUseFailure, Stop>[] {matcher?, hooks: [{type: process, command, args?, timeoutMs?, statusMessage?, enabled?} or {type: command, command, async?, shell?, timeout?, timeoutMs?, statusMessage?, enabled?}]}` | strict at `hooks` and `events` | false / 60000 / 32768 / {} | configured hook runner; PROJECT hooks are held back (diagnostic below) | none |
| `provider`, `model` (legacy, unknown to the schema) | see 2a.3 | | legacy importer (first run only) | ignores |

Diagnostics (pinned texts, zod 4): one wrong value ANYWHERE in a file drops the WHOLE file
(`config_file_invalid`, severity error, `loaded: false`), except an invalid MCP server, which
drops only that server (`config_mcp_server_invalid`, warning, path `mcp.servers.<name>`). Message
= `<dotted path>: <zod message>`, `<config>` for the root, `<server>` for a server root, issues
joined by `; `. Samples: `permission.mode: Invalid option: expected one of "plan"|"build"|"edit"|"yolo"|"guarded"|"auto"`;
`network.timeout: Too small: expected number to be >0`; `features.mcp: Invalid input: expected
boolean, received string`; `modelAnomalyGuard.toolCallWarningThreshold: Invalid input: expected
int, received number`; `hooks.events: Unrecognized key: "Bogus"`; `<config>: Invalid input:
expected object, received array`; `mcp.servers must be a JSON object; ignoring all MCP servers.`;
`command: Invalid input: expected string, received undefined`; `<server>: Unrecognized key:
"bogus"`. JSON syntax errors carry the ENGINE's text (bun/JSC here: `JSON Parse error: Unrecognized
token '/'` for a `//` comment, `Unexpected EOF` for an empty file, a UTF-8 BOM is refused); the
shipped program runs on Node (V8), whose texts differ: not pinnable here. A project file with
`hooks`: `config_project_hooks_pending_trust` "Project hooks are pending workspace trust and remain
blocked" (path `hooks`, warning), hooks dropped, the rest kept. Diagnostics are only logged
(`logConfigDiagnostics`: JSONL warn "Config file failed to load" / "MCP server config skipped" /
"Project hooks pending workspace trust"); nothing is shown to the user on `--prompt`.

Legacy spellings (pinned): MCP `environment` -> `env`; `enable` -> `enabled` (`enable: false`
wins over `enabled: true`); `timeout`, `startup_timeout_sec` dropped; type `remote` -> `http`; no
type + `command` -> `stdio`, + `url` -> `http`; `http_headers` -> `headers`. Plugin id
`zcode-cua@zcode-plugins-official` -> `computer-use@zcode-plugins-official` in enabledPlugins,
options, suppressedBuiltins, AND THE FILE IS REWRITTEN ON DISK at load (`persistPluginConfigMigration`,
temp file + rename, mode 0600).

## 4. Precedence and merging (pinned P2)

Order (createConfig): DefaultRuntimeConfig < user file < each project file in discovery order
(then an explicit `projectConfigPath`) < `ZCODE_*` environment < CLI overrides.

THE QUIRK, pinned for EVERY object key: `mergeConfigs` does `Object.assign(result, config)`
before its "deep merge", so a higher layer that names an object key REPLACES that whole object,
and every field it does not name falls back to the DEFAULT, not to the lower layer. Holds for
`modelStream`, `permission`, `storage`, `network`, `features`, `memory`, `skills`, `skill`
(skillOverrides), `command` (commandOverrides), `logging`, `toolConcurrency`, `modelAnomalyGuard`
(default fields kept, lower layer's lost), `ui`. Pinned examples: user `permission {mode: plan,
allowedTools: [Read]}` + project `permission {disallowedTools: [Bash]}` -> mode `build`,
allowedTools []; user `storage.dir` + env `ZCODE_SESSION_DB_PATH` -> dir back to `~/.zcodium`;
user `ui {locale: zh-CN, theme: dark}` + `--locale en-US` -> theme back to `auto`; user
`memory {use: false}` + project `memory {}` -> use true. A layer that does not name the key
leaves it alone. Four project files (`repo/zcode.json`, `repo/.zcode/config.json`,
`repo/sub/zcode.json`, `repo/sub/.zcode/config.json`, cwd `repo/sub`): each object key comes from
the LAST file that names it (mode `plan` of the first file lost to the second file's
`permission {allowedTools}`; server `a` lost to `b`).
Real merges (three exceptions): `plugins` (dirs union in order, enabledPlugins by id, options by
id and key, extraKnownMarketplaces by id but never from a project file), `hooks` (events
appended per event; enabled = any layer enabled; project hooks never reach it), `mcp.servers`
(resolveEffectiveMcpServers: project < user < env < cli BY SERVER NAME, so the USER SHADOWS THE
PROJECT here, the reverse of every other key; the project side is the last project file's
`mcp`). Project stdio servers get `cwd` resolved against the file's base directory (default
`.`); user servers keep `cwd` as written.
Project file discovery: from the nearest directory holding `.git` (directory or file) above
the working directory down to it, in each `zcode.json` then `.zcode/config.json`; a broken
project file is skipped with its diagnostic, the others load. (With no `.git` above at all lane t2
pinned: the working directory only; not re-pinnable here, the scratch tree lies inside a git
repository.)

## 5. Environment variables

### 5a. The config layer `parseEnvConfig` (adapters env-config.adapter.ts), pinned P2

Only keys with the exact prefix `ZCODE_` (the renamed `ZCODIUM_*` spellings are NOT seen here:
case env-zcodium_names gave `{}`). Applied as one layer above the project files, with the same
object replacement.

| Variable | Config key | Parsing (pinned) |
|---|---|---|
| `ZCODE_STORAGE_DIR` | storage.dir | as is; `""` ignored by the store (default kept) |
| `ZCODE_SESSION_DB_PATH`, alias `ZCODE_SESSION_DB` | storage.sessionDbPath | both set: the one enumerated last wins (insertion order of the environment) |
| `ZCODE_HTTP_PROXY` | network.httpProxy | as is |
| `ZCODE_NO_PROXY` | network.noProxy | as is |
| `ZCODE_AGENT_CA_CERT` | network.caCertFile | as is |
| `ZCODE_HTTP_TIMEOUT`, alias `ZCODE_TIMEOUT` | network.timeout | `Number()`, NaN -> 0, `""` -> 0; NO range check (0 accepted) |
| `ZCODE_LOG_FORMAT` | logging.format | lower-cased; `text`/`json`, anything else -> `text` |
| `ZCODE_MAX_TOOL_CONCURRENCY` | toolConcurrency.maxConcurrency | `Number()`, NaN -> 0; NO range check (-3 accepted); `getToolConcurrencyConfig()` reads it directly, default "10" |

No variable sets permission, features, mcp, ui, logging.level or anything else of the file
(`ZCODE_LOG_LEVEL`, `ZCODE_PERMISSION_MODE`, `ZCODE_UI_LOCALE`: `{}`).

### 5b. Runtime env preparation (cli/src/env.ts `prepareCliRuntimeEnv`), pinned P2

`ZCODE_RUNTIME_ENV` is forced to `production` unless set (`development` when the entry point is
`packages/cli/src/*.ts`). Beta: `ZCODE_BETA=1`, `ZCODE_ENV=beta` or an argv entry named
`zcode-beta` set BOTH `ZCODIUM_STORAGE_DIR` and `ZCODE_STORAGE_DIR` to `~/.zcode-beta` unless a
storage dir is already given. Renamed variables (`packages/shared/src/env-names.ts`
`readExternalEnvVar`): the `ZCODIUM_*` name wins, the old `ZCODE_*` name still works with a
console warning `[env] 环境变量 <old> 已更名为 <new>，旧名本版本仍兼容，请尽快迁移`: DATA_BASE_DIR,
BASE_URL, CDN_BASE_URL, DEPS_BASE_URL, DIST_BASE_URL, REMOTE_ASSET_CDN_BASE_URL,
CONVERSATION_SHARE_WEB_URL, BUILTIN_PROVIDER_CONFIG_FILE, PERSONAL_PROVIDER_CONFIG_FILE,
STORAGE_DIR, SERVER_WORKSPACE, SERVER_AUTH_TOKEN, PROJECT_DIR, DIST_HOME, DIST_BIN_DIR,
PLUGIN_ROOT, PLUGIN_DATA. `.env` files: see 1b (walk up from the working directory, values do
not override the environment).

### 5c. Every other variable the command line program reads (static: consumers found by name
in the sources the CLI imports; values and defaults read from the code, NOT probed)

| Variable | Consumer (original) | Meaning / default | Screen today |
|---|---|---|---|
| `ZCODIUM_DATA_BASE_DIR` (legacy `ZCODE_DATA_BASE_DIR`) | cli provider-runtime-env.ts | base of `.zcodium/v2` (personal + built-in provider files); default homedir | none |
| `ZCODIUM_DATA_ROOT_ACTION` | cli main.ts, services data-root | what the data root initialization does with an unowned `~/.zcodium` (see 1c) | none |
| `ZCODIUM_STORAGE_DIR` (legacy `ZCODE_STORAGE_DIR`), `ZCODE_BETA`, `ZCODE_ENV` | cli env.ts | beta storage default `~/.zcode-beta` (5b) | none |
| `ZCODE_BUILTIN_PROVIDER_CONFIG_FILE`, `ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE`, `ZCODE_PERSONAL_PROVIDER_CONFIG_FILE` (ZCODIUM_ spellings via readExternalEnvVar) | cli provider-runtime-env.ts, provider-node runtime-paths.ts | provider files (2a.1) | none |
| `ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE`, `ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG` | shared officialPlatformPolicy.ts (createZCodeApp `setOfficialServiceSwitches`) | `"1"` turns on the plugin marketplace CDN / the built-in provider CDN download; default OFF | none |
| `ZCODE_RUNTIME_ENV` | shared runtime-env | production/development (5b); `x-release-channel` header | none |
| `ZCODE_APP_VERSION`, `ZCODE_BUILD_COMMIT_ID`, `ZCODE_DEBUG` | shared env.ts | version for headers, build id, debug | none |
| `ZCODE_MODEL_RETRY_MAX_RETRIES` / `_BASE_DELAY_MS` / `_BACKOFF_FACTOR` / `_MAX_DELAY_MS` | adapters model/retry-policy.ts | 10 / 2000 / 2 / 60000 | none (own retry) |
| `BASH_DEFAULT_TIMEOUT_MS`, `BASH_MAX_TIMEOUT_MS` | core tool/bash-timeout-policy.ts (runtime-config.ts `bashTimeoutPolicy`) | 120000 / 600000 | lane t2 Bash: to check |
| `TASK_MAX_OUTPUT_LENGTH` | core handlers/task-output.ts | TaskOutput limit | lane t2/t3: to check |
| `ZCODE_EMBEDDED_SEARCH_COMMAND` | bootstrap app/embedded-search-backend.ts | embedded search backend command | lane t2 (`EMBEDDED_SEARCH_BRANCH_ENABLED`) |
| `ZCODE_RG_BINARY`, `ZCODE_BFS_BINARY`, `ZCODE_UGREP_BINARY`, `ZCODE_GIT_BINARY` | shared runtime-tool-runtime.ts, adapters plugins | tool binaries | lane t2: to check |
| `ZCODE_WINDOWS_OUTPUT_ENCODING` | adapters exec/outputEncoding.ts | Windows only | n/a |
| `ZCODE_LOG_DIR`, `ZCODE_LOG_CONSOLE` | adapters logging/index.ts | log directory (default `~/.zcodium/cli/log`), `"1"` = also to console | none |
| `ZCODE_HTTP_PROXY`, `ZCODE_NO_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY` (and lower-case) | adapters network/http-config.ts, subprocess-env.ts | proxy for model requests and child processes | none |
| `ZCODE_REMOTE_HTTP_PROXY`, `ZCODE_REMOTE_NO_PROXY`, `ZCODE_REMOTE_RUNTIME_NETWORK_AUTHORITY` | shared runtimeEnv.ts | remote runtime proxy (desktop) | none |
| `ZCODE_TOOL_ENV_PASSTHROUGH_JSON`, `ZCODE_SESSION_ID`, `ZCODE_PROJECT_DIR`, `ZCODE_SKILL_DIR`, `ZCODE_PLUGIN_ROOT`, `ZCODE_PLUGIN_DATA`, `ZCODE_PLUGIN_ID`, `ZCODE_PLUGIN_NAME` | shared runtime-env, core skill/hooks, adapters plugins | set BY the program for child processes (tools, hooks, plugins); passthrough JSON adds variables | none |
| `ZCODE_MESSAGE_ENABLED` | bootstrap app-config-options.ts `isMessageEnabled` | `1`/`true` enables messages (channels) | none |
| `ZCODE_DYNAMIC_WORKFLOW_MODE` | shared dynamic-workflow-feature.ts | dynamic workflow default (also `--workflow-mode`) | none (no workflows) |
| `ZCODE_GEN_UI_OUTPUT_ROOT` | shared node/genUiPaths.ts (runtime-config.ts `genUiOutputRoot`) | gen-ui output | none |
| `ZCODE_MAILBOX_ROOT` | bootstrap create-app.ts | mailbox root | none |
| `ZCODE_CREDENTIAL_SECRET` | adapters auth/credential-cipher.ts | key of the credential cipher | none |
| `ZCODE_WORKSPACE_IDENTITY`, `ZCODE_OFFICIAL_MCP_DEV_TRUSTED_ORIGINS`, `ZCODE_SERVICE_AUTHORITY_MODE`, `ZCODE_DESKTOP_CONTEXT_PROMPT_ENABLED`, `ZCODE_MODEL_TELEMETRY_ENABLED`, `ZCODE_TELEMETRY_*` | shared (official MCP auth, service authority, desktop, telemetry) | desktop/official/telemetry; the port has no telemetry (PORTING 7) | none |
| `ZCODIUM_BASE_URL`, `_CDN_BASE_URL`, `_DEPS_BASE_URL`, `_DIST_BASE_URL`, `_REMOTE_ASSET_CDN_BASE_URL`, `_CONVERSATION_SHARE_WEB_URL`, `ZCODE_ENDPOINT_ORIGIN` | shared zcodeEndpoint.ts and others | official endpoints (`HTTP-Referer` = endpoint origin, `https://zcode.z.ai` by default) | none |
| `ZCODE_CUA_*`, `ZCODE_NODE_REPL_*`, `ZCODE_E2E_*`, `ZCODE_DEBUG_NETWORK_*`, `CLAUDE_PLUGIN_ROOT`, `NODE_ENV`, `NODE_V8_COVERAGE` | computer use, node REPL host, end-to-end tests, debugging | internal plumbing | none |
| `HOME`, `USERPROFILE`, `SHELL`, `PATH`, `COMSPEC`, `LANG`, `LANGUAGE`, `LC_ALL`, `TZ`, `TERM`, `COLORTERM`, `NO_COLOR`, `FORCE_COLOR`, `CI`, `XDG_CACHE_HOME`, `LOCALAPPDATA` | home, shell selection, locale detection (`ui.locale auto`), colours, caches | system | partly (HOME, SHELL in lane t2) |

## 6. Command line options and subcommands (pinned: `zcode --help` of the original, P0)

Parser: `parseArgs` strict (cli/src/arguments.ts) after `extractDisallowedToolsArgs`. Unknown
option: the message, a blank line, then the help on stderr, exit 1.

| Option | Type | Consumer / effect | Screen today |
|---|---|---|---|
| (no command) / `tui` | | full-screen TUI | `polybius chat` |
| `-p, --prompt <text>` | string | headless single prompt (default mode yolo) | none |
| `--attach <path>` (repeat) | string[] | files for `--prompt` | none |
| `--cwd <path>` | string | working directory | none (process cwd) |
| `--mode <m>` | build/edit/plan/yolo/guarded (case-insensitive); else `Unsupported --mode value: <v>. Supported modes: build, edit, plan, yolo, guarded.` | `runtimeConfig.mode` -> `createConfigCliOverrides` permission.mode (REPLACES the file's whole `permission` object, section 4) | `--mode` (+ `--yolo`, `POLYBIUS_MODE`) |
| `--disallowed-tools`, `--disallowedTools <tools...>` | comma/space list, `web_search` -> `WebSearch`; empty: `<flag> requires at least one tool.` | `toolDisallowlist` -> permission.disallowedTools | none |
| `--locale <l>` | en-US/zh-CN/fa-IR/auto | `uiLocale` -> ui.locale (replaces `ui`) | none |
| `--resume <id>`, `-c, --continue` | | session reopen; together: `--resume and --continue cannot be used together.` | `--resume`, `--continue`/`-c` |
| `--toolsearch-mode <auto/native/local/off>` | default off; else `--toolsearch-mode must be one of auto, native, local, off.` | `runtimeConfig.toolSearch.mode` | none |
| `--force-mcs` | boolean | mid-conversation system projection (Anthropic) | none |
| `--workflow-mode <disabled/onDemand/alwaysOn>` | default disabled | dynamic workflows | none |
| `--target <text>`, `--target-replace` | | headless session goal | none |
| `--surface <terminal/desktop>` | | presentation surface | none |
| `--browser-use headless`, `--browser-executable <path>`, `--no-browser` | | browser use / OAuth URL | none |
| `--memory-bench` | | with `--prompt` | none |
| `--json`, `--output-format <text/json/stream-json>`, `--no-color`, `--verbose`, `-f, --force`, `--stdio`, `--prepare-storage` | | output and process options | none |
| `-a/--all`, `--available`, `--keep-data`, `-s/--scope`, `--sparse` | | `plugins` subcommand flags | none |
| `-h, --help`, `-v, --version` | | | none |
Subcommands: `app-server`, `agent-server` (protocol), `commands list`, `doctor`, `login
[zai|bigmodel]`, `logout`, `plugins|plugin list|install|uninstall|enable|disable|update|validate|marketplace`,
`skills list`, `tui`, `version`, `help`, `hooks` (workspace hook trust), the storage migration
command. NONE of them takes a model, endpoint, key or base URL: the original has no
`--model`/`--base-url`/`--api-key`/`--system`/`--temperature`/`--top-p`/`--max-tokens`/
`--context-window` (the screen's own options, section 12).

## 7. Slash commands that change configuration (code read; texts not probed)

| Command | Writes | Where |
|---|---|---|
| `/model [id]` | session model + `saveDefaultModelSelection({providerId, modelId, options: {reasoningLevel}})` | personal file `defaultModelSelection` (`NodeModelSelectionConfigRepository.saveConfiguredDefault`) |
| `/effort [level]` | `setThoughtLevel` + the same default selection save | personal file |
| `/mode [mode]` | session mode; the mode the session ends in is saved per project | database `local_setting` (namespace permission, key mode) (lane t2 pinned) |
| `/locale <l>` (handler exists, not in the help list) | `updateUiLocaleInFileConfig` | user file `ui.locale` (atomic write) |
| `/plugins ...`, `plugins` subcommand | `updatePluginEnabledInFileConfig`, `updatePluginOptionsInFileConfig`, `removePluginFromFileConfig`, `add/removeSuppressedBuiltinInFileConfig`, `enablePluginsByDefaultInFileConfig` | user (or workspace) config file `plugins.*`; `~/.zcodium/cli/plugins/installed_plugins.json` |
| `/mcp connect/disconnect` | session only | none |
| `/skill`, `/goal`, `/expert`, `/dwf`, custom commands | session/database rows (goal: `session_target`) | database |
| approval "always allow in this project" | database `local_setting` (namespace permission, key ruleset) | lane t2 pinned |
| `hooks` subcommand | workspace hook trust | `workspace-hook-trust-cli.ts` (user config hooks + trust store) |

## 8. Stored settings in the database (lane t2 pinned; not re-probed)

`local_setting` (scope project, keyed by the project id of the directory): namespace
`permission` key `mode` `{"mode":"build"}` (read at app start only when no start mode is
configured: precedence `--mode` > stored project mode > `permission.mode` of the files) and key
`ruleset` `{"version":1,"allow":[...]}`; legacy table `permission` (read as fallback). The screen
keeps its own per-project rows (mode, grants, auto-compact, trusted MCP servers; keyed by the
exact directory, a decided deviation).

## 9. Other files the original reads as configuration (code read)

| File | Found how | Consumer |
|---|---|---|
| `~/.zcodium/AGENTS.md` (user scope, HOME or USERPROFILE) + the first `AGENTS.md` walking up from the working directory to the project root | adapters context/index.ts `resolveUserInstructions` (priority files `["AGENTS.md"]`, joined by a blank line) | the prompt's instructions. Screen today: `~/CLAUDE.md` or `~/AGENTS.md` (an earlier lane's choice; the original reads neither of those two paths) |
| `~/.zcodium/agents/`, `W/.zcode/agents/` | P0 strace | subagent profiles |
| skills: `skills.roots`, plugin skills, `~/.zcodium/...` | code | Skill tool (screen: none) |
| custom commands (`commands list`) | bootstrap custom-commands.ts (createConfig `commandOverrides`) | none on the screen |
| `~/.zcodium/v2/credentials.json` | createSharedZCodeCredentialStore | login tokens/keys (cipher key `ZCODE_CREDENTIAL_SECRET`); format not pinned (no login run: it would contact Z.AI/BigModel) |
| `~/.zcodium/v2/provider_config.json` | 2b | providers, model rules, default model + reasoning level; API keys in plain text |
| built-in `zcode-builtin.json` | 2a.1 | 23 provider templates (section 10) |
| `.env` | 1b | variables (development and `--prompt` runs) |
| plugin files `~/.zcodium/cli/plugins/...`, plugin `.mcp.json`, `hooks/hooks.json` | P0 | plugins (screen: none) |

## 10. Built-in provider definitions (DATA only, pinned: lanes/t4/builtin_providers_probe.ts)

`env -i HOME=$PWD/lanes/t4/scratch/data-home PATH=$PATH ./x js lanes/t4/builtin_providers_probe.ts`:
`zcode-builtin.json` 177,894 bytes, `{schemaVersion, revision, config: {providerConfigRules:
{templateRules[23], providerRules[0]}, modelConfigRules: {modelRules[84], modelApiRules[72],
providerSiteRules[56], templateModelRules[253], builtinProviderModelRules[0]}}}`. The 23
templates (id, api type, access, hosts): zai-api (anthropic-messages, zhipu-coding-plan-api-key,
api.z.ai), zai-standard-api (openai-chat-completions, api-key, api.z.ai), bigmodel-api
(anthropic-messages, zhipu-coding-plan-api-key, open.bigmodel.cn), bigmodel-standard-api
(openai-chat, open.bigmodel.cn), moonshot-kimi (anthropic, api.moonshot.cn), minimax (anthropic,
api.minimaxi.com), deepseek (anthropic, api.deepseek.com), qwen-alibaba-model-studio-cn
(anthropic, dashscope.aliyuncs.com), qwen-alibaba-model-studio-intl (openai-chat,
dashscope-intl.aliyuncs.com), xiaomi-mimo (anthropic, api.xiaomimimo.com), openai
(openai-responses, api.openai.com), anthropic (anthropic, api.anthropic.com), xai
(openai-responses, api.x.ai), openrouter (anthropic, openrouter.ai), opencode-go-chat /
-messages / -responses and opencode-zen-responses / -messages / -chat (opencode.ai), orcarouter
(openai-chat, api.orcarouter.ai), cheaperinference (api.cheaperinference.com), cheapaimodel
(api.cheapaimodel.ai). Chinese services among them: zai/bigmodel (Zhipu), moonshot-kimi,
minimax, deepseek, qwen (Alibaba, cn and intl), xiaomi-mimo. A template needs a key in the
personal file to become a provider (`providerRules[0]` here: none active by default).

## 11. Where the original contacts a service by default

| Place | Default in the CLI | Measured |
|---|---|---|
| built-in provider config CDN refresh (`downloadZCodeBuiltinRelease`, check at start and every 60 s) | gated: `isOfficialServiceEnabled("clientConfig")`, off unless `ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG=1` | P0 + P1 (8 CLI runs): 0 netjail denials |
| plugin marketplace CDN (`cdn-marketplace.json`) | gated by `ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE=1`, off | P0: file looked up, no connection |
| plugin update checks (`plugins update`, bootstrap plugins.ts) | only on that command | not run |
| `login [zai|bigmodel]` OAuth, standalone account refresh | only after a login (credentials present) | not run |
| model request headers to ANY provider: `HTTP-Referer: https://zcode.z.ai`, `X-Title: Z Code@cli`, `X-ZCode-Agent: glm`, OS/platform/timezone/language headers, session/trace/request ids | always (2c) | pinned at the stand-in |
| model requests themselves, reasoning `high` + thinking on by default | to the selected provider only | pinned |
| title generation, memory extraction, compaction summaries | use the session's model (declared provider); not on `--prompt` (`--memory-bench` turns extraction on) | title not seen on `--prompt` |
| WebFetch / WebSearch tools, http MCP servers | only when called or declared | not run |
| telemetry (`ZCODE_TELEMETRY_*`, `ZCODE_MODEL_TELEMETRY_ENABLED`) | not ported (PORTING 7) | 0 denials |

## 12. The screen today and who would consume each key

The screen's own sources (crates/polybius/src/chat.rs, lane t3): options `--base-url`,
`--model`, `--system`, `--temperature`, `--top-p`, `--max-tokens`, `--theme dark|light`,
`--thinking shown|folded`, `--mode`, `--yolo`, `--no-memory`, `--no-home-file`, `--check`,
`--resume`, `--continue|-c`, `--no-save`, `--context-window`, `--auto-compact`; variables
`POLYBIUS_BASE_URL`, `POLYBIUS_MODEL`, `POLYBIUS_API_KEY`, `POLYBIUS_SYSTEM`, `POLYBIUS_MODE`,
`POLYBIUS_MEMORY`, `POLYBIUS_SAVE`, `POLYBIUS_CONTEXT_WINDOW`, `POLYBIUS_AUTO_COMPACT`; build-time
`POLYBIUS_DEFAULT_BASE_URL` (default `http://127.0.0.1:8080/v1`). Partial readers of the
original's sources: lane t2 `chat_store.rs` (`storage.sessionDbPath` of user + project files,
`ZCODE_SESSION_DB_PATH`, `ZCODE_SESSION_DB`), lane t2 `chat_mcp.rs` (`features.mcp`,
`mcp.servers`).

| Group of keys | Today | Would be consumed by (file, lane) |
|---|---|---|
| model, endpoint, key, context window, output limit, reasoning level (personal file + legacy import + `/model`, `/effort`) | `--base-url`/`--model`/`POLYBIUS_*`, window from the server or `--context-window`, `--max-tokens`; no reasoning switch | `chat_config.rs` (t4) over `zc-provider` + `zc-provider-node`, feeding chat.rs `ChatOptions` (t3) |
| permission.mode, allowed/disallowedTools, autoApprove* | `--mode`, per-project row | chat.rs / `ChatSession` (t3), permission core (t3) |
| storage.dir, storage.sessionDbPath, `ZCODE_STORAGE_DIR`, `ZCODE_SESSION_DB*` | t2's own reader (sessionDbPath only) | `chat_store.rs` (t2) via `chat_config.rs` |
| features.mcp, mcp.servers | t2's own reader | `chat_mcp.rs` (t2) via `chat_config.rs` |
| features.compact / rewind / subagent / skill / memory, memory.use | not read | chat.rs, chat_agent, chat_subagent (t3); memory is the coordinator's |
| network.* , `ZCODE_HTTP_PROXY` etc., modelStream.idleTimeoutMs, retry variables | not read | the endpoint client (zc-net / chat_agent, t3) |
| toolConcurrency, modelAnomalyGuard, BASH_* timeouts | not read | chat_tools / exec (t3, t2) |
| ui.theme, ui.locale | `--theme`; English only | chat_view (t3) |
| logging.* , `ZCODE_LOG_*` | the screen writes no JSONL log | none yet |
| hooks, plugins, skills, skill/command overrides | features not ported | none yet |

## 13. Decisions for the coordinator and the user (options, recommendation)

D1. Precedence where a `POLYBIUS_*` option/variable and an original key set the same thing
(mode, endpoint/model, context window, theme). Options: (a) the screen's option/variable wins
over every original source (command line > POLYBIUS_ variable > original sources > defaults);
(b) original sources win; (c) the original's own layer order with POLYBIUS_ as an extra layer
between `ZCODE_*` and the command line. RECOMMEND (c), which equals (a) for command line options:
a typed option is the user's newest word, as in the original (CLI overrides last).

D2. Does the screen WRITE the original's files (personal provider file on `/model`, user file on
`/locale`, plugin migration rewrite, legacy import that creates `~/.zcodium/v2/provider_config.json`,
the data root marker/move)? Options: (a) read only, never write; (b) write exactly what the
original writes; (c) write only on an explicit user action (`/model` save), never at start.
RECOMMEND (c), and NEVER the data root move (1c) nor the at-load plugin rewrite: the user's
running original shares these files.

D3. Port the object-replacement quirk of `mergeConfigs` (section 4) or merge field by field?
Options: (a) byte-faithful quirk; (b) real deep merge. RECOMMEND (a) for parity (the user's
files were written against the original); name it in the module text.

D4. Model selection without `--model`: (a) the original's way (personal file
`defaultModelSelection`, legacy import), with `--base-url`/`--model` as overrides; (b) keep the
screen's options only. RECOMMEND (a) + overrides, so one configured llama.cpp provider works with
no option at all.

D5. Request shape: the original sends reasoning `high` + thinking on by default, and its
identifying headers (`HTTP-Referer: https://zcode.z.ai`, `X-Title`, `X-ZCode-Agent: glm`, OS and
timezone headers). Options: (a) send the same; (b) send none of the identifying headers. RECOMMEND
asking the user; technically (a) is parity, (b) leaks nothing to a local server.

D6. Built-in provider templates (23, seven Chinese services): port as data, never contacted
unless the user declared a key AND selected the model; the CDN refresh and marketplace stay
unported (off by default in the original too). RECOMMEND exactly that.

D7. Instruction files: the original reads `~/.zcodium/AGENTS.md` + the nearest `AGENTS.md` up
to the project root; the screen reads `~/CLAUDE.md` or `~/AGENTS.md`. Options: (a) the
original's set; (b) keep the screen's; (c) both. RECOMMEND asking the user (an earlier lane's
choice stands until then).

D8. Diagnostics: the original only logs them; the screen could show them as notices (brief part
2 says so). RECOMMEND notices on the screen (one row per diagnostic, the original's texts).

## 14. Not pinned, and why

- Behaviour with no `.git` anywhere above the working directory: the scratch tree lies inside a
  git repository (lane t2's pin quoted).
- JSON syntax error texts of the shipped Node build: the probes run on bun (JSC).
- Values of `ZCODIUM_DATA_ROOT_ACTION`; the credential file format (would need a login, which
  contacts Z.AI/BigModel); `/model`, `/effort`, `/locale` texts and files (TUI not driven);
  title generation in the TUI; the AGENTS.md lookup (code read only); every variable of 5c
  (static: names and consumers, no probe).
- The `anthropic` legacy kind request shape (the stand-in speaks only chat completions; the
  `openai` kind's path and body keys are pinned).

## 15. Requests

None yet: every request (t2's `chat_store` and `chat_mcp` onto `chat_config.rs`, t3's options and
`ChatOptions` from it) depends on D1 to D4 and is written after the coordinator answers.

## Files of this lane so far

Probes: `lanes/t4/guard.ts` (the HOME guard every probe imports), `cli_main_probe.ts`,
`model_e2e_probe.ts`, `standin_openai.ts`, `config_probe.ts`, `builtin_providers_probe.ts`,
`json_parse_probe.ts`, `json_parse_probe2.ts`, `port_probe.ts`, `stracesum.c`,
`model_side_probe.ts` (BRIEF-3), `model_save_probe.ts` and `runtime_config_probe.ts` (BRIEF-4);
printouts under `lanes/t4/scratch/` (cli0 strace, e2e-out, config-out, jsonp-out, port-out,
model-side-out, model-save-out, runtime-config-out).

## 16. BRIEF-2 part 1: the adapters, ported and tested (2026-12-01)

| File (crates/zc-adapters/src/config/) | State |
|---|---|
| `schema.rs` | done: every key, type, default, legacy spelling, MCP normalizer, plugin id migration in memory, diagnostics |
| `file_config_adapter.rs` | done: load, `/locale` save, the 7 plugin saves, atomic write 0600, `js_json_parse` (JSC texts) |
| `project_config_adapter.rs` | done: discovery (zc-shared walk), hooks held back + diagnostic, stdio `cwd` resolution |
| `env_config_adapter.rs` | done: 8 variables, 2 aliases, `Number()` parsing, no range check |
| `config_merger.rs` | done: the object-replacement quirk kept (named in the module text), plugins/hooks merge |
| `index.rs` | done: ConfigPortImpl (store, observers, sources), `get_all_json` (JS key order), typed `get_all` |
| `config_factory.rs` | done: createConfig, MCP user-shadows-project, plugin sources, hook snapshot, resolveWorkspaceStorageDir |

Tests (`ZC_LANE=t4 ./x test -p zc-adapters --lib config::`): 17 passed, 0 failed. Clippy on
lane files: 0 findings. The pinned values:
- `config_factory::tests::the_68_create_config_cases_print_what_the_original_printed`: replays
  all 68 cases of `config_probe.ts` and compares 175 printed lines with the probe printout,
  byte for byte (0 differing lines; the 8 `prepareCliRuntimeEnv` lines belong to cli/env.ts).
- `file_config_adapter` tests: 135 `JSON.parse` inputs (JSC error texts, key order, numbers),
  30 edge files through `load_file_config` (zod texts, MCP shapes, skills paths), the `/locale`
  save (6 cases) and the plugin saves (11 cases), file text and mode 0600 as the original wrote.
- `env_config_adapter` tests: 17 number spellings, section order, the exact prefix.
- `index` tests: get/has/set/subscribe/sources/merge of the port as `port_probe.ts` printed.

JSON syntax error wording: JavaScriptCore's (bun), the only engine the probes run on (`./x js`).
The shipped original runs on Node, whose V8 words them differently (`Unexpected end of JSON
input`); V8 cannot be pinned under the wrapper, so it is not reproduced.

Deviations from the original (each named in the module text):
1. The plugin id migration is not WRITTEN BACK to the file at load (answer 2); it still happens
   in memory, so the loaded values are the same.
2. Diagnostics are logged only through an injected logger factory; the original defaults to its
   JSONL log under `~/.zcodium/cli/log`, which this port never writes at load.
3. `homedir()` and `process.env` are parameters (`ConfigFactoryOptions.home`, `.env`).
4. JSON values JavaScript holds and Rust cannot: a number beyond the double range (`1e400`, and
   `ZCODE_HTTP_TIMEOUT=Infinity`) is the largest finite double (the original refuses `1e400` in a
   file with `expected number, received Infinity`); a lone surrogate escape is U+FFFD; a
   non-BMP character in token position is named U+FFFD in the error. Nesting deeper than 1,000
   containers is refused with `Maximum call stack size exceeded.` (JSC parsed 5,000).
5. The typed `RuntimeConfig` view truncates fractions where the contract holds integers
   (`network.timeout: 1.5` gives 1 there; `get_all_json` keeps 1.5).
6. `get` of a key with neither value nor default answers null (the original throws `Config key
   not found: <key>`; `try_get` keeps the error).
7. A file that exists but cannot be read gives the Rust I/O error text in its diagnostic.
8. `readPositiveNumber` (declared, never called in the original) is not ported.

The data root marker (pinned in scratch, not built, the coordinator decides): the original's
`main.ts` calls `initializeDataRootNonInteractive({createdBy: "cli", action})` before anything
else, on EVERY start (even `--help`). It reads `~/.zcodium/.zcodium-root.json`: absent directory
-> creates it with the marker; marker present with product `dev.zcodium.app` and schema 1 ->
ready, nothing written; directory without marker (`unowned`, reason manifest-missing) or with
another product (`unowned`, product-mismatch) or unreadable / unsupported schema (`corrupt`) ->
by `ZCODIUM_DATA_ROOT_ACTION` (trimmed, lower-cased): `fresh` (default, also for unknown values,
with a warning) MOVES the directory aside to `~/.zcodium.unowned-<timestamp>` (or `.corrupt-`)
and writes a new marker; `migrate` copies legacy roots (`~/.zcode`) into a new root; `fail`
throws without writing. The marker as written (157 bytes, 2-space JSON):
`{"product":"dev.zcodium.app","schemaVersion":1,"createdBy":"cli","createdAt":"<ISO time>",
"firstSeenVersion":"<app version>"}` (file `lanes/t4/scratch/cli0/home/.zcodium/.zcodium-root.json`;
code `packages/services/src/data-root/initializer.ts`, `ownership.ts`). Consequence for a user
who runs both programs: if polybius ever created `~/.zcodium` without the marker, the next start
of the original would move the user's whole `~/.zcodium` aside. The port writes nothing there at
load, so the question arises only for the saves (`/model`, `/effort`, `/locale`) on a machine
where `~/.zcodium` does not exist yet.

Checks run at the end of part 1: `ZC_LANE=t4 ./x test -p zc-adapters` 136 passed, 0 failed
(17 of them this lane's); `ZC_LANE=t4 ./x clippy-mine -p zc-adapters` 0 findings;
`ZC_LANE=t4 ./x mine -p polybius -p zc-bootstrap` 0 errors, 0 warnings in all files;
`ZC_LANE=t4 ./x fmt-mine` applied; `grep -nP '[^\x00-\x7F]'` over the lane's files: nothing.

## 17. BRIEF-2 part 2: NOT STARTED (stopped at part 1 for context size). Resume plan

API to build on (all in `zc_adapters::config`, re-exported by `index.rs`):
`create_config(&ConfigFactoryOptions { working_directory, env: Vec<(String,String)>, home,
cli_overrides: Option<Value>, user_config_path: None => <home>/.zcodium/cli/config.json, .. })`
-> `ConfigResult { config: RuntimeConfig (typed), config_json, config_port, sources: { user,
project: { diagnostics, paths, .. }, mcp.server_sources, .. } }`; `ConfigDiagnostic { code,
file_path, message, path, severity }`; `js_json_parse` (for the raw user file: the legacy
`provider`/`model` keys pass the schema but are not in the patch);
`update_ui_locale_in_file_config(path, UiLocale, home)` (the `/locale` save).

Plan for `crates/polybius/src/chat_config.rs`:
1. `ScreenConfig::load(inputs)`: inputs = injected home, working directory, environment list,
   and the screen's overrides (mode/yolo, locale if any, base URL, model, key, context window,
   max tokens). Layers (answer 1): `POLYBIUS_MODE` as a patch `{permission: {mode}}` merged
   BELOW the command line patch inside `cli_overrides` (both scope Cli, the command line last;
   the replacement quirk then applies to `--mode` exactly as in the original). Keep
   `mode_given: bool` so the screen consults the stored per-project mode only when no mode was
   given (original: `--mode` > stored project mode > files).
2. Diagnostics: one notice text per diagnostic (user first, then project), suggested form
   `config <file>: <message>`; never fatal.
3. Model side: personal file `<base>/.zcodium/v2/provider_config.json` (`ZCODIUM_DATA_BASE_DIR`
   / legacy `ZCODE_DATA_BASE_DIR`, else home) read only, through zc-provider-node's
   `personal_provider_config_repository.rs` + `provider_config_file_codec.rs`; when it does not
   exist, the legacy import of `provider`/`model` of the raw user file IN MEMORY (port the
   original `bootstrap/src/app/legacy-cli-personal-provider-config-importer.ts` (224 lines) and
   `legacy-cli-model-config.ts` (124) into this lane's zc-bootstrap files; polybius does not
   depend on zc-bootstrap, so either the coordinator adds that dependency (manifest: request)
   or chat_config mirrors the import with its origin named); built-in templates as data only.
   Resolve to { base URL, key, model id, context window (`properties.contextWindow`), output
   limit (`optionSpecs.maxOutputTokens.max`, else 32000 as pinned in 2c), reasoning rule }.
   `--base-url`/`--model`/`POLYBIUS_BASE_URL`/`POLYBIUS_MODEL` override. No network.
4. Tests (scratch homes beside the test executable): the llama.cpp example of 2d resolves to its
   endpoint; overrides win; a provider without key gives the original's failure text
   (`Model creation failed`, 2c; pin the exact text first); a broken file gives its diagnostic
   and the defaults.
5. Then `lanes/t4/REQUESTS.md` (t3: start from ScreenConfig, instruction files of answer 7,
   notices, `/model` `/effort` `/locale`; t2: `chat_mcp.rs`, `chat_store.rs` onto it) and the key
   table (every key of section 3 with its consumer).

## 18. BRIEF-3 part 1 (2026-12-01): the screen's loaded configuration

### 18a. The model side of the original, pinned (probe `lanes/t4/model_side_probe.ts`)

Run: `env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js lanes/t4/model_side_probe.ts`
(358 lines, `lanes/t4/scratch/model-side-out/1796186031120.txt`; netjail: no connection). Part I
replays the legacy import on 40 inputs and 6 files; part R builds the original's registry
(`NodeProviderRegistryRuntime` over the shipped `zcode-builtin.json` and a scratch personal file,
`createNodeModelSelectionFacade`, `resolveInitialModelSelection`) for 15 cases. Findings:
- The built-in release is REQUIRED for every configured model, personal ones included: with an
  empty release (same lists, all empty) or with only its three generic `modelMatch ".*"` API-type
  rules, the llama model stays out of the registry (`required-field-missing` for `enabled`,
  `properties.requiresMfjsToolSchema`, ...; 10 and 9 issues) and the initial selection is none.
  With the shipped release it resolves to: contextWindow 32768 (personal), reasoning levels
  `["disabled","enabled"]` with the generic openai-chat-completions map, maxOutputTokens max 4096
  with map `{'max_completion_tokens': maxOutputTokens}`.
- The legacy default selection carries no reasoning level, so it is invalid
  (`reasoning-level-missing`); the initial selection falls back to the registry order with the
  model's HIGHEST level (`enabled` for the generic rules, `max` for GLM-5.3), source
  `registry-fallback`. A level the model does not publish (`high` on the llama model) is
  `reasoning-level-not-supported`.
- Missing key: provider issue `required-field-missing` `缺少必填配置 providers.local.access.apiKey`;
  missing base URL: `缺少必填配置 providers.local.api.baseUrl`; the provider leaves the registry
  (selection `provider-not-found`), the original then fails `Model creation failed`
  (core/src/runtime/methods/turn.ts `MODEL_CREATION_FAILED_MESSAGE`). A legacy provider without
  models also yields no registry provider.
- Request body fields per level, from the model's option maps (zc-option-map, restricted CEL):
  openai-chat `enabled` -> `{"thinking":{"type":"enabled"},"enable_thinking":true,
  "reasoning_effort":"high","reasoning":{"effort":"high"},"max_completion_tokens":4096}`,
  `disabled` -> `thinking.type disabled, enable_thinking false, reasoning_effort "none",
  reasoning.effort "none"`; anthropic `enabled` -> `{"thinking":{"type":"adaptive"},
  "output_config":{"effort":"high"},"max_tokens":32000}`; openai-responses `enabled` ->
  `{"reasoning":{"effort":"high"},"max_output_tokens":32000}`.
- A broken personal file (bad JSON, schemaVersion 9) degrades to the empty layer in memory with a
  recovery event (`SyntaxError: JSON Parse error: Property name must be a string literal`,
  `UnsupportedProviderConfigVersionError: Provider Config schemaVersion 9 高于当前支持的 1`); the
  original keeps the file as it is.
- `builtin:zai` with a key imports as template provider `zai-api` (models GLM-5.3, GLM-5.3-Flash,
  base URL on api.z.ai: data only, never contacted).

### 18b. Built: the legacy import in zc-bootstrap (DONE)

`crates/zc-bootstrap/src/app/legacy_cli_model_config.rs` (`parse_legacy_cli_model_config`,
`parse_model_target`) and `app/legacy_cli_personal_provider_config_importer.rs`
(`import_legacy_cli_personal_provider_config`, `read_legacy_cli_personal_provider_config(path,
home)`, `import_legacy_cli_configured_default`, `LegacyCliImportError`). Never writes.
`ZC_LANE=t4 ./x test -p zc-bootstrap legacy_cli`: 5 passed, 0 failed; the 40 inputs print 60
lines identical to the probe's (zod issue texts included), the 6 file cases 6 identical lines.
`./x mine -p zc-bootstrap`: 0 diagnostics.

### 18c. Built: `crates/polybius/src/chat_config.rs` (DONE)

`ScreenConfig::load(&ScreenConfigInputs { home, working_directory, env, command_line:
ScreenCommandLine { env_mode, mode, base_url, model }, builtin_release })`, never fails, never
writes, no network. Accessors: `config()` (typed `RuntimeConfig`, every key), `config_json()`,
`sources()` (MCP server sources, user/project paths), `port()`, `permission_mode()`,
`mode_given()`, `notices()`, `storage_dir()` (R-PROF-1 d), `session_db_path()`, `model()`
(`ScreenModel::{Override, Configured{selection, source, endpoint}, Default, Unusable{reasons}}`),
`endpoint()`, `session_selection()` (R-PROF-1 c), `resolve_selection(ModelSelection) ->
EffectiveModelSelectionResult` (R-PROF-1 a, the original facade), `endpoint_for(&ModelSelection)
-> Option<ScreenEndpoint>` (R-PROF-1 b: provider id, request model id, base URL, key, API type,
headers, context window, output limit, `ReasoningRule { levels, level, level_map,
max_output_tokens_map }`), `registry_models()`, `configured_default()`,
`personal_layer_origin()`, `personal_provider_file()`, `model_failure()`.
Decisions inside (named in the module text):
- Screen layers: `POLYBIUS_MODE` (env) below `--mode` (command line), both as the one
  `cliOverrides` patch; a screen mode replaces the whole `permission` object of the files (the
  pinned quirk, config_probe `layers-cli-permission-replaces`). `mode_given` = either was given.
- Model choice: any of `--base-url`, `--model`, `POLYBIUS_BASE_URL`, `POLYBIUS_MODEL` -> Override
  (exactly today's endpoint, `POLYBIUS_API_KEY` its key); else the configuration's initial
  selection; else, when the configuration declares no personal provider and no default, the
  build's default URL; when it declares some and none can run -> `Unusable` (the original fails
  every turn with `Model creation failed`), reasons = the registry issues + the default's issue.
- The screen's own endpoint answers selections of the provider id `polybius` (when no registry
  provider has that id), so a profile model `polybius/<id>` runs on it.
- Context window and output limit of a configured model always come from the registry
  (the built-in rules give every model a default: 200000 / 32000, pinned), as in the original.
Tests (`ZC_REF_REQUIRED=1 ZC_LANE=t4 ./x test -p polybius chat_config`): 10 passed, 0 failed:
the llama example (endpoint, key, window 32768, limit 4096, levels, maps, nothing written under
the scratch home, personal file not created), the resolver's 8 probe selections + `polybius/*`,
overrides by option and by variable with a child still resolving `local/m1`, a provider without
a key (`Unusable`, the two reason texts, `Model creation failed`), a broken user file (diagnostic
+ legacy import notice, defaults), the personal file wins over the legacy keys (`personal-two`:
order x2,x1; x1 65536/8192; b anthropic), a broken / future-version personal file (notice, file
kept byte for byte, empty layer), a template key (`zai-api`, GLM-5.3 max), the mode layers, the
default URL with the official-switch notice, storage under home and `ZCODE_STORAGE_DIR`,
`ZCODE_DATA_BASE_DIR` with its rename notice. The tests that need the shipped built-in release
read it from the reference tree beside the repository (skip with a note when absent, fail under
`ZC_REF_REQUIRED`), as `chat_tools`' golden tests do. Clippy on lane files: 0 findings.

### 18d. Requests written: `lanes/t4/REQUESTS.md` R-CFG-1 to R-CFG-15

Coordinator: R-CFG-1 (the built-in release as a data file of polybius), R-CFG-2 (zc-option-map
dependency of polybius), R-CFG-3 (data root marker before any save), R-CFG-4 (the first save
writes the whole in-memory layer). Lane t3: R-CFG-5 (start from ScreenConfig), 6 (notices),
7 (permission), 8 (features), 9 (stream, network, tool concurrency), 10 (ui, `/locale`),
11 (instruction files, answer 7), 12 (profiles and subagent models: the answer to R-PROF-1),
13 (`/model`, `/effort`). Lane t2: R-CFG-14 (`chat_mcp`), R-CFG-15 (`chat_store`).

### 18e. The key table: every key with its consumer after the requests

| Key / variable | Read by `ScreenConfig` | Consumer after the requests |
|---|---|---|
| `$schema` | ignored by the schema, as the original | none (no behaviour) |
| `modelStream.idleTimeoutMs` | `config().model_stream` | t3 endpoint client (R-CFG-9) |
| `permission.mode` | `permission_mode()`, `mode_given()` | t3 start mode (R-CFG-7) |
| `permission.allowedTools`, `disallowedTools`, `autoApproveHighRisk`, `allowMediumRiskInAuto` | `config().permission` | t3 permission core (R-CFG-7) |
| `storage.dir`, `ZCODE_STORAGE_DIR` | `storage_dir()` | t3 agent profiles (R-CFG-12); the instruction file root (R-CFG-11) |
| `storage.sessionDbPath`, `ZCODE_SESSION_DB_PATH`, `ZCODE_SESSION_DB` | `session_db_path()` | t2 `chat_store` (R-CFG-15) |
| `network.httpProxy` / `noProxy` / `caCertFile` / `timeout`, `ZCODE_HTTP_PROXY`, `ZCODE_NO_PROXY`, `ZCODE_AGENT_CA_CERT`, `ZCODE_HTTP_TIMEOUT`, `ZCODE_TIMEOUT` | `config().network` | t3 endpoint client (R-CFG-9) |
| `features.compact` / `rewind` / `subagent` / `skill` | `config().features` | t3 (R-CFG-8) |
| `features.memory`, `memory.use` | `config().features`, `config().memory` | t3 + coordinator decision (R-CFG-8) |
| `features.mcp`, `mcp.servers.<name>` | `config().features.mcp`, `config().mcp.servers`, `sources().mcp` | t2 `chat_mcp` (R-CFG-14) |
| `features.<other>` | kept in `config_json()` | none: no such feature |
| `plugins.*` (enabled, dirs, enabledPlugins, extraKnownMarketplaces, options, suppressedBuiltins) | `config().plugins`, `sources().plugins` | no consumer: plugins do not exist on the screen |
| `skills.*`, `skills["<path>"]`, `skill.<path>`, `command.<path>` | `config().skills`, `skill_overrides`, `command_overrides` | no consumer: the screen has no skill catalogue or custom commands (Skill tool refuses) |
| `logging.level`, `logging.format`, `ZCODE_LOG_FORMAT` | `config().logging` | no consumer: the screen writes no JSONL log |
| `ui.locale` | `config().ui.locale` | t3 (R-CFG-10; the screen is English only) |
| `ui.theme` | `config().ui.theme` | t3 theme when `--theme` absent (R-CFG-10) |
| `toolConcurrency.maxConcurrency`, `ZCODE_MAX_TOOL_CONCURRENCY` | `config().tool_concurrency` | t3 tool batch (R-CFG-9) |
| `modelAnomalyGuard.*` | `config().model_anomaly_guard` | no consumer: the anomaly guard is not ported on the screen |
| `hooks.*` (user file; project hooks held back pending trust) | `config().hooks`, `sources().project.workspace_hook_snapshot` | no consumer: hooks do not exist on the screen |
| `provider.<id>`, `model` (legacy keys of the user file) | the in-memory legacy import (`personal_layer_origin() == LegacyImport`) | `ScreenConfig::model()` -> t3 (R-CFG-5) |
| personal file `providerConfigRules`, `modelConfigRules`, `defaultModelSelection` | `model()`, `registry_models()`, `configured_default()`, `resolve_selection`, `endpoint_for` | t3 (R-CFG-5, 12, 13) |
| built-in release (`zcode-builtin.json`), `ZCODE_BUILTIN_PROVIDER_CONFIG_FILE`, `ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE` | `load_builtin_release` | the registry (R-CFG-1 for the bundled data) |
| `ZCODE_PERSONAL_PROVIDER_CONFIG_FILE`, `ZCODIUM_DATA_BASE_DIR`, `ZCODE_DATA_BASE_DIR` | `personal_provider_file()` | the registry; `/model` save (R-CFG-13) |
| `ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG`, `ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE` | one notice each when `1` | none: never downloaded (answer 6) |
| `POLYBIUS_MODE` | `ScreenCommandLine::env_mode` | the start mode (R-CFG-5, 7) |
| `POLYBIUS_BASE_URL`, `POLYBIUS_MODEL`, `POLYBIUS_API_KEY` | read by `ScreenConfig` | the override endpoint (R-CFG-5) |
| `POLYBIUS_SYSTEM`, `POLYBIUS_MEMORY`, `POLYBIUS_SAVE`, `POLYBIUS_CONTEXT_WINDOW`, `POLYBIUS_AUTO_COMPACT` | not read (the screen's own switches) | t3 `parse_args`, unchanged |

## 19. BRIEF-4 part 1 (2026-12-01): the answers to R-CFG-1 to R-CFG-4 (DONE)

### 19a. Pinned on the original: the saves (probe `lanes/t4/model_save_probe.ts`)

Run: `env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js lanes/t4/model_save_probe.ts`
(89 lines, `lanes/t4/scratch/model-save-out/1796188393333.txt`; a first run without part 2,
`1796188055417.txt`, is identical in its 73 lines: deterministic). Part 1 runs the original's
`/model` / `/effort` save (`NodeModelSelectionConfigRepository.saveConfiguredDefault` over
`NodePersonalProviderConfigRepository` with `importLegacy = readLegacyCliPersonalProviderConfig`,
polling off) on 12 cases; part 2 the `/locale` save (`updateUiLocaleInFileConfig`) on 4. Findings:
- The personal file is written `JSON.stringify(canonical, null, 2)` without a final newline,
  mode 600; new directories 755 under umask 022; no lock file, no temporary file and no
  `.zcodium-root.json` is left. A first save on a home without the file writes the legacy import
  plus the selection (1205 bytes for the llama example, `disabled`); `null` removes
  `defaultModelSelection`; a selection without level is saved without `options`; `options: {}`
  is kept. The encoder puts `providerId` LAST in `providerModelRules` entries.
- An existing file (also 4-space pretty or with legacy keys in the user file) is rewritten
  canonical, mode 644 -> 600; the legacy keys are not read.
- A broken file (`SyntaxError: JSON Parse error: Property name must be a string literal`) or a
  newer version (`UnsupportedProviderConfigVersionError: Provider Config schemaVersion 9` + the
  original's Chinese text) is NOT changed and the save throws; a legacy file that does not parse
  or fails zod throws too and creates no personal file, but `.zcodium/v2` (the lock's directory)
  is created in all these cases.
- A legacy file the import cannot express (`apiKeyRequired: false`) imports as nothing: the save
  writes only `providerOrder: []`, empty rules and the selection (379 bytes).
- An invalid selection (`modelId: ""`) throws zod's `too_small` AFTER the import was written
  (the file then holds the import with its own default `local/m1`).
- `/locale`: the user file pretty-printed with 2 spaces plus a final newline, mode 600, other keys
  kept, `ui.locale` replaced in place; no file -> `{"ui":{"locale":...}}` (40 bytes); a broken
  file is kept and refused with `Unable to parse config file as JSON: <path>`.
- The original's `/model` / `/effort` answer on a failed save
  (`cli/src/command-center/model-selection.ts`): `\nWarning: The current selection is active,
  but could not be saved as the default for new sessions: <message>`; without model or level:
  message `Current model selection is incomplete.` (source read, not probed).
- Memory defaults: `features.memory: true`, `memory.use: true` (`config_probe.ts`, line
  `defaults`); the original's Project Memory needs both (`bootstrap/src/app/runtime-config.ts`:
  `memory.enabled` from `features.memory`, `memory.use`).

### 19b. Built in `crates/polybius/src/chat_config.rs`

- R-CFG-1: `BUNDLED_BUILTIN_RELEASE` (`include_str!("zcode_builtin.json")`); `builtin_release:
  None` = bundled. `BUILTIN_RELEASE_MISSING` replaced by `BUILTIN_RELEASE_UNREADABLE` (a release
  named by a variable or input that cannot be read). The tests no longer need the reference tree;
  one test compares the bundled file with it byte for byte when it is there.
- R-CFG-2: `ScreenEndpoint::option_fields()` (normal request: declared max, else
  `DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS` 32000, the original's
  `resolveNormalRequestMaxOutputTokens`) and `option_fields_with(max_output_tokens)` (a step
  budget the caller capped, the original's `resolveModelStepMaxOutputTokens`). Empty map for the
  screen's own endpoint.
- R-CFG-3 (c) and R-CFG-4: `save_default_selection(Option<&ModelSelection>) -> Result<Option<
  ModelSelection>, String>` runs the ported repositories of the original (zc-provider-node) with
  the legacy import = the in-memory layer of the load (or the import's error message), polling
  disabled, both repositories disposed after the call. `save_locale(UiLocale)` runs
  `update_ui_locale_in_file_config` on `get_default_config_path(home)`. `selection_save_warning`,
  `SELECTION_INCOMPLETE_MESSAGE`. No marker, no data root move (module text).
- Memory: `memory_switches_off()`, `memory_explicitly_off()`, `memory_off_notice()`.
- The three non-ASCII source lines rewritten (`legacy_cli_personal_provider_config_importer.rs`
  lines 82 and 718: `\u{...}` escapes, the test constant as `concat!` of raw pieces and one
  escaped piece; `chat_config.rs` comment in ASCII). Both files: 0 non-ASCII bytes (checked by a
  tcc UTF-8 scanner, control: decoded bytes = non-ASCII bytes).

### 19c. Tests and checks (measured)

- `ZC_REF_REQUIRED=1 ZC_LANE=t4 ./x test -p polybius --lib chat_config`: 16 passed, 0 failed
  (12 before, 1 changed count, 4 new: bundled file byte for byte, unreadable release, 16 request
  bodies, memory switches (5 cases), the selection save (12 cases, 72 printout lines reproduced
  exactly, modes normalised to the process umask), the locale save (4 cases, 16 lines)).
- `ZC_LANE=t4 ./x test -p polybius` (all targets, lane t3's tests included): 280 passed, 0
  failed, 1 ignored (lib 140, agent_loop 74, approval 37 + 1 ignored, bash_tool 20, file_tools 3,
  home_file 3, tools 3).
- `ZC_LANE=t4 ./x test -p zc-bootstrap`: 5 passed, 0 failed (the escaped Chinese line compares).
- `./x clippy-mine -p polybius` and `-p zc-bootstrap`: no findings in lane t4's files.
- The embedded save printout was compared with the generator's output with `cmp`: identical
  (92 lines, 22,011 bytes).
- Deviations: the save's legacy import is the layer read at load (the original re-reads the user
  file under the lock; identical unless that file changed meanwhile); a broken personal file's
  save error is mapped to the original's wording because zc-provider-node reads with serde_json
  (R-CFG-16).
- Not verified: a run without the reference tree (it cannot be hidden without moving it; only
  the byte comparison reads it, by code); the screen's use (lane t3 wires it); the original's
  `/model` command end to end (the probe calls the repository the command calls).

## 20. BRIEF-4 part 2 (2026-12-01): `crates/zc-core/src/runtime/methods/config.rs` (DONE)

The original (`core/src/runtime/methods/config.ts`, 295 lines) is 24 functions over the runtime
as `this` (`AgentRuntimeInternal`). That runtime is not ported (`runtime/internal.rs`,
`types.rs`, `runtime.rs`, `agent_runtime.rs` are one-line skeletons), nor are most callees
(`helpers/project.rs`, `permission_broker.rs`, `child_client_ports.rs` skeletons; exposure,
model-contract, embedded-search-branch, tool-event-mirror, context-refresh,
session-shell-environment, execution-state of the runtime: no port). Decision (the convention of
`compact_active.rs`): every function with logic of its own is a free function over a small host
trait naming exactly the members it reads and writes; the unported callees are host methods,
each named with its file. Ported: `update_config` (`ConfigUpdateHost`), `get_mode`,
`get_plan_enabled` (over `RuntimeConfigFields`, with zc-shared's `resolve_execution_state`),
`get_active_turn_info` (`ActiveTurnSource`, `ActiveTurnInfo`, `ActiveTurnKind`), `get_tools` and
`invalidate_tool_cache` (`RuntimeToolsHost`; the cache, the embedded-search seam, the ported
provider order, the lazy tool-search check, WebSearch, projection), `notify_external_child_
session_event` (`ChildEventHost`), `get_context_builder` (`ContextBuilderHost`),
`get_pending_permission_requests` (`PermissionBrokerView`). Named, not ported (no logic of their
own: plain members or one-line delegations to unported files): getToolRegistry,
getToolExecutor, getSessionEventStore, getSessionId, getProjection, subscribeEvents,
setWorkingDirectory, get/setSessionModelSelection, setExecutionState,
initializeSessionShellEnvironmentIfNeeded, getSessionShellSelection,
ensureSessionPersistedForExternalActivity, createChildClientPorts, getProjectId.

Probe `lanes/t4/runtime_config_probe.ts` (the original's functions called with fake runtimes):
`env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js lanes/t4/runtime_config_probe.ts`,
72 lines, `lanes/t4/scratch/runtime-config-out/1796189045558.txt`, embedded in the tests (checked
with `cmp` against the generator's output: identical). Findings: a mode or plan change writes
both `mode` (parsed) and `planEnabled`; the reminder flag is set only when the plan flag flips
(`!next`); legacy `mode: "plan"` = planning on with the base mode kept; an unknown mode keeps
both; `language: ""` is a change; each of language and output style rebuilds the prefix once
when no turn is active (2 for both), never during a turn; `getMode` returns the stored string
as it is (`plan`, even `bogus`); the tool cache is filled once without a model (embedded search
filter + order) and filtered per call; `resolveToolSearchMode` is asked only for ToolSearch /
DeferredToolCall with a model, and its throw ends `getTools`; the interaction mirror re-notifies
under the parent session (`tool_subagent_<agentId>_<callId>`) only for the `permission_*` type
VALUES with a tool call id; the context builder is created once (no memory root,
`persistEnvInfo: false`); `getPendingPermissionRequests` without a broker throws the engine's
`TypeError: undefined is not an object (evaluating 'broker.listPendingRequests')`, a broker
without the function gives `[]`.

Tests: `ZC_LANE=t4 ./x test -p zc-core`: 252 passed, 0 failed (8 of them new in
`runtime::methods::config`, every one of the 72 printout lines compared; the callees' answers
fed to the hosts are read from the same printout). `./x clippy-mine -p zc-core`: no findings in
lane t4's files. The file: 1,260 lines, 0 non-ASCII bytes. After part 2, `./x test -p polybius`
(all targets): 281 passed, 0 failed, 1 ignored (lib 141: lane t3 added a test meanwhile).
Not verified: the functions inside a real runtime (none exists in Rust yet); `ledger/port.tsv`
still says `todo` for this file (the ledger is the coordinator's, R-CFG-17).

## 21. BRIEF-5 (2026-12-02): what lanes t2 and t3 asked of `ScreenConfig` (parts 1 to 4 DONE)

### 21a. Probe `lanes/t4/config_sources_probe.ts` (the original, two runs)

`lanes/t4/guard.ts` now moves the working directory to `lanes/t4/scratch/cwd` (`./x js` starts bun
in the repository root), takes `scratch` from its own location, and has a no-home mode
(`T4_NO_HOME=1`: HOME unset, `os.homedir()` must throw, no variable may name any passwd home).
- Scratch home: `env -i HOME=$PWD/lanes/t4/scratch/sources-home PATH=$PATH ./x js
  lanes/t4/config_sources_probe.ts`: 38 lines, `lanes/t4/scratch/sources-out/1796210154291.txt`;
  a second run (`1796210808181.txt`) is identical in its 37 lines without the summary.
- No home: `env -i PATH=$PATH T4_NO_HOME=1 unshare -U --map-user=54321 --map-group=54321 ./x js
  --preload ./lanes/t3/sea_stub.ts lanes/t4/config_sources_probe.ts` (uid 54321 has no passwd
  entry, so `os.homedir()` really fails; no shim): 14 lines,
  `lanes/t4/scratch/nohome-out/1796210167498.txt`.
Findings:
- K (24 lines): the source of a key by the flip test (each stating layer's file rewritten with a
  different valid value; the layers whose rewrite changes the effective value). One layer for
  every replaced key; `default` when a later layer names the object without the key (user
  `idleTimeoutMs: 600000` + project `modelStream: {}`: default; user `ui.locale` + project
  `ui.theme`: locale default; env `ZCODE_STORAGE_DIR` hides the user's `sessionDbPath`); an
  invalid user value (-1) drops the whole user file: default; `plugins.dirs` has two sources
  (user and project, the union); a project server comes from the last project file with `mcp`.
  The original's own `configPort.getSources(key)` says `system` for every key (the port is
  created from the merged patch), so the flip test is the ground truth used.
- L (8 lines): `/locale` writes `getLocaleConfigPath`: the project file when the merged project
  files hold `ui.locale` (`ui_locale_path`, the last file naming it), else the user file. Quirk:
  `repo/zcode.json` with `ui.locale` and a deeper `repo/sub/zcode.json` with only `ui.theme` ->
  the USER file is written (merged project `ui` has no locale) although `uiLocalePath` names
  `repo/zcode.json`; an invalid project locale (`fr-FR`) -> user file; `.zcode/config.json` is
  later than `zcode.json` in one directory; a missing user file is created (2-space JSON + newline).
- M (5 lines): the file whose `mcp` object supplies the project servers is the last project
  file with an own `mcp` object, an empty `mcp: {}` included (it wipes the earlier servers).
- H (14 lines): bun `ENOENT: no such file or directory, uv_os_homedir`; node (the production
  engine) `SystemError` `A system error occurred: uv_os_homedir returned ENOENT (no such file or
  directory)`, code `ERR_SYSTEM_ERROR`. `getDefaultConfigPath`, `resolvePath("~/x")`,
  `createConfig` without a user path (also with `skipUserConfig`) throw it; with an explicit user
  path `createConfig` loads (project `repo/zcode.json`, locale en-US, servers [p], storage dir
  `~/.zcodium`, user not loaded). The CLI provider step throws it without a data base variable;
  with `ZCODIUM_DATA_BASE_DIR` or `ZCODE_DATA_BASE_DIR` it passes `homedir()` (then fails to find
  the bundled release in the reference tree, unrelated). The locale save to the user file throws
  it. The original command line program does not start: a data-root module calls `homedir()` at
  import, exit status 1 (bun prints the uncaught error with its source lines).

### 21b. Built

- `crates/zc-adapters/src/config/config_factory.rs`: `ConfigLayer { scope, path, config }`,
  `create_config_with_layers(options) -> (ConfigResult, Vec<ConfigLayer>)` (`create_config` is
  now its first half; one private `merge_layers` does the merge and the MCP server resolution for
  both), `effective_config_json(layers)`, `config_key_source_layers(layers, path) -> Vec<usize>`
  (the flip test on the Rust merge: a stating layer counts when a different value changes the
  effective value; a stated scalar must also BE the effective value, for the port's four
  truthiness-tested strings, e.g. `ZCODE_STORAGE_DIR=""`).
- `crates/polybius/src/chat_config.rs` (all additions; no signature changed):
  - Part 1 (R-T3-CFG-2): `ConfigKeySource { Default, UserFile(path), ProjectFile(path),
    Environment, ScreenVariable, CommandLine }`, `key_sources(&[&str]) -> Vec<ConfigKeySource>`,
    `key_source(&[&str]) -> Option<ConfigKeySource>`, `model_stream_idle_timeout_set() -> bool`.
    The command line layer is `CommandLine` when `--mode` was given, else `ScreenVariable`
    (`POLYBIUS_MODE`; no counterpart in the original).
  - Part 2 (R-T3-CFG-3): `locale_config_path() -> Result<String, String>` (the original's
    `getLocaleConfigPath`); `save_locale` writes there (same signature; was always the user file).
  - Part 3 (R-T2-CFG-1): `project_mcp_file() -> Option<&str>`.
  - Part 4 (R-T2-HOME-2): `load_without_home(&ScreenConfigInputs)` (ignores `inputs.home`),
    `home_dir() -> Option<&str>`, `try_storage_dir()`, `try_session_db_path()`,
    `NO_HOME_FAILURE` (node's text), `USER_FILE_UNEXPANDED`. Without a home: user file not read
    (`skip_user_config`), `sources().user.path` and `sources().plugins.paths.user` are
    `~/.zcodium/cli/config.json`, one `config_file_invalid` diagnostic (error) with
    `NO_HOME_FAILURE` for that file (also the notice `config ~/.zcodium/cli/config.json: ...`), no
    legacy import, the personal file only where `ZCODE_PERSONAL_PROVIDER_CONFIG_FILE` /
    `ZCODIUM_DATA_BASE_DIR` / `ZCODE_DATA_BASE_DIR` locate it (else `personal_provider_file()` is
    `~/.zcodium/v2/provider_config.json`, nothing read, model `Default`), `home()` is "" (lane t2's
    `configured_session_db_path` keeps refusing `~/` paths for it), `save_default_selection`
    without a located personal file and `save_locale` to the user file return `NO_HOME_FAILURE`.

### 21c. Tests and checks (measured)

- `ZC_LANE=t4 ./x test -p zc-adapters`: 140 passed, 0 failed (new:
  `config_factory::tests::the_source_of_a_key_is_the_layer_the_originals_flip_test_names`, the 15
  K cases, all 24 lines compared, and the layers re-merged equal the loaded value in each case;
  the 68 `createConfig` cases still pass on the refactored factory).
- `ZC_REF_REQUIRED=1 ZC_LANE=t4 ./x test -p polybius --lib chat_config`: 20 passed, 0 failed
  (4 new: key sources (7 probe cases + the two screen mode layers), the locale file (8 L lines
  compared verbatim), the project MCP file (5 M lines verbatim), the no-home load).
- `ZC_REF_REQUIRED=1 ZC_LANE=t4 ./x test -p polybius` (all targets, lane t3's tests included):
  307 passed, 0 failed, 0 ignored (lib 151, agent_loop 89, approval 38, bash_tool 20,
  file_tools 3, home_file 3, tools 3). `-p zc-bootstrap`: 5 passed, 0 failed.
- `./x clippy-mine` on polybius and zc-adapters: no findings in lane t4's files; `./x fmt-mine`
  applied; `./x mine -p polybius`: whole build 0 errors, 0 warnings. Non-ASCII bytes:
  0 in `chat_config.rs`, `config_factory.rs`, `config_sources_probe.ts`, `guard.ts`.
- The embedded K, L and M expectations were compared with the probe printout by `cmp`: identical.
- Deviations: without a home the original does not start; the screen loads without the files
  under a home (above). `key_source` has no counterpart in the original (its port says `system`).
- Not verified: the screen's use of the new accessors (lanes t2 and t3 call them); a no-home run
  of the Rust screen itself (the test calls `load_without_home` directly; no process without a
  home was started for polybius); the original under node for anything but `os.homedir()`.
- Part 5 (R-CFG-16) not started: `crates/zc-provider-node` is not in `guard-manifest/lanes/t4.files`;
  the save's error mapping stays as it is.
- Scratch leftovers (no `rm`): `lanes/t4/scratch/sources-cwd/README` and
  `lanes/t4/scratch/nohome-cwd/README`, written before the guard took over the working directory.
