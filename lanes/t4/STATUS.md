# Lane t4 STATUS: the configuration of the original (part 1, the inventory)

State: PART 1 DONE (inventory written, 2026-12-01). Nothing is ported; part 2 waits for the
coordinator's answer to the decisions in section 13.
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

## Files of this lane so far (probes only, nothing ported)

`lanes/t4/guard.ts` (the HOME guard every probe imports), `cli_main_probe.ts`,
`model_e2e_probe.ts`, `standin_openai.ts`, `config_probe.ts`, `builtin_providers_probe.ts`,
`stracesum.c`; printouts under `lanes/t4/scratch/` (cli0 strace, e2e-out, config-out).
