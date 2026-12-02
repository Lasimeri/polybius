# Lane t4 requests (files lane t4 does not own)

## 2026-12-01 (BRIEF-3: the screen's loaded configuration)

The one loaded value is `polybius::chat_config::ScreenConfig` (see `lanes/t4/STATUS.md` 18c for
its accessors, section 19 for BRIEF-4's additions). Every request below consumes it; none needs a
file of lane t4 changed. Updated 2026-12-01 (BRIEF-4): R-CFG-1 to R-CFG-4 are done or answered;
R-CFG-5, 8, 10 and 13 name the final calls; R-CFG-16 is new.

### Coordinator

R-CFG-1 DONE (BRIEF-4). `chat_config::BUNDLED_BUILTIN_RELEASE` (`include_str!("zcode_builtin.json")`,
177,930 bytes, compared byte for byte with the reference file by
`the_bundled_release_is_the_original_file_byte_for_byte` when the reference tree is there).
`ScreenConfigInputs::builtin_release: None` now MEANS the bundled release; the screen passes
`None`. The two `ZCODE_BUILTIN_PROVIDER_*` variables still win; a release they name that cannot
be read is a notice plus `chat_config::BUILTIN_RELEASE_UNREADABLE` among the reasons of
`ScreenModel::Unusable`. `BUILTIN_RELEASE_MISSING` no longer exists (it had no caller). Every
chat_config test runs on the bundled release.

R-CFG-2 DONE (BRIEF-4). `ScreenEndpoint::option_fields(&self) -> Result<serde_json::Map<String,
Value>, String>`: the fields of a normal request (output budget = the declared
`optionSpecs.maxOutputTokens.max`, else `chat_config::DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS`
32000, the original's `resolveNormalRequestMaxOutputTokens`), and
`ScreenEndpoint::option_fields_with(&self, max_output_tokens: u64)` for a step whose budget the
caller has capped (the original's `resolveModelStepMaxOutputTokens`, core
`runtime/methods/model-token-limits.ts`: lane t3's when it sizes steps). Empty map for the
screen's own endpoint (override, default). Pinned: 16 bodies of `model_side_probe.ts`
(`the_request_fields_of_each_level_are_the_original_bodies`).

R-CFG-3 ANSWERED (option c until the user decides the marker): the saves write without a marker,
never `.zcodium-root.json`, never move or rename a data root (module text of `chat_config.rs`).

R-CFG-4 ANSWERED and BUILT: `ScreenConfig::save_default_selection` writes the whole in-memory
layer on the first save (pinned byte for byte, see R-CFG-13).

R-CFG-16 (coordinator, or whoever owns `crates/zc-provider-node`) the personal repository reads
the file with serde_json (`read_json_file_if_exists`), so a syntax error reads `trailing comma at
line 1 column 23` where the original (bun) says `JSON Parse error: Property name must be a string
literal`. `save_default_selection` maps it back for a file that does not parse
(`zc_adapters::config::file_config_adapter::js_json_parse`, the wording of the rest of the port);
the faithful fix is `js_json_parse` inside `read_json_file_if_exists`. Test: the save printout
line `personal-broken 1 result` of `the_selection_save_writes_what_the_original_writes` with the
mapping removed.

### Lane t3 (`crates/polybius/src/chat.rs`, `chat_session.rs`, `chat_agent.rs`, `chat_subagent.rs`, `chat_view.rs`)

R-CFG-5 (lane t3: `chat::run`, `chat::parse_args`) start from the loaded value. In `chat::run`,
before the session is built: `let config = chat_config::ScreenConfig::load(&ScreenConfigInputs {
home: <HOME>, working_directory: <cwd>, env: std::env::vars().collect(), command_line:
ScreenCommandLine { env_mode: <POLYBIUS_MODE parsed>, mode: <--mode or --yolo, parsed>,
base_url: <--base-url only when typed>, model: <--model only when typed> }, builtin_release:
None /* the bundled release, R-CFG-1 done */ })`. `parse_args` must therefore keep whether `--base-url` / `--model` were
typed (today it folds `POLYBIUS_BASE_URL` and the default into one string); `chat_config` reads
`POLYBIUS_BASE_URL`, `POLYBIUS_MODEL` and `POLYBIUS_API_KEY` itself. Then:
- `ChatOptions::endpoint` = `chat_client::Endpoint::new(&e.base_url, e.api_key.clone())` and
  `ChatOptions::model` = `e.model_id` for `config.endpoint() == Some(e)`;
- `ScreenModel::Unusable { reasons }`: the screen opens, shows the notices, and every turn ends
  with the error row `chat_config::MODEL_CREATION_FAILED_MESSAGE` (`Model creation failed`, the
  original's text) without a request;
- an endpoint whose `api_type` is not `OpenaiChatCompletions` (anthropic-messages,
  openai-responses providers): a notice `<provider>: <api type> is not spoken by this screen yet`
  and the same refusal (the screen speaks chat completions only);
- headers: send `e.headers` (the user's own declaration) and never the original's identifying
  headers (answer 5);
- window and limit: for `ScreenModel::Configured`, `e.context_window` is the window and
  `e.max_output_tokens` the request's output limit unless `--context-window` /
  `--max-tokens` were typed (the screen's options win, answer 1); for the override and the
  default the screen behaves as today;
- reasoning (R-CFG-2 done): merge `e.option_fields()?` (or `e.option_fields_with(step_budget)?`
  when the step's output budget is capped) into the request body for a configured model, as the
  original's `createModelOptionMapFetch` patches the body (the map's keys replace the body's);
  an `Err(text)` fails the turn with that text. For the override and the default the map is
  empty (nothing is sent unless the user sets a level).
Screen: with the llama example of `lanes/t4/STATUS.md` 2d in `~/.zcodium/cli/config.json` and no
option, the status row names `local/m1` and requests go to `http://127.0.0.1:8080/v1`. Test: a
scratch home with that file and `.git` in the workspace: `parse_args(&[])` + load gives
`Endpoint { base_url: "http://127.0.0.1:8080/v1", api_key: Some(<placeholder>) }`, model `m1`;
with `--base-url http://127.0.0.1:9/v1` the endpoint is that one and the model is `None`.

R-CFG-6 (lane t3: `chat::run` / `App::new`) the notices: every `config.notices()` text as one dim
notice row at start, in order, before the agent profile notices. Test: a scratch user file
`{ "permission": { "mode": "plan" }, }` gives the rows `config <path>: JSON Parse error: Property
name must be a string literal` and `legacy provider import <path>: SyntaxError: JSON Parse error:
Property name must be a string literal` (`chat_config::tests::
a_broken_user_file_gives_its_diagnostic_and_the_defaults`).

R-CFG-7 (lane t3: `ChatSession`, permission core) the permission defaults: the start mode is
`config.permission_mode()` when `config.mode_given()` or when the project has no stored mode
(the stored per-project mode wins only over the files, as `--mode` > project > files in the
original); `config.config().permission.allowed_tools` / `disallowed_tools` /
`auto_approve_high_risk` / `allow_medium_risk_in_auto` feed `PermissionService` as the
original's `permission` runtime config. Test: user file `{"permission":{"mode":"plan",
"disallowedTools":["Bash"]}}` starts in plan with Bash denied; with `--mode edit` it starts in
edit and Bash is allowed again (the original's replacement quirk, pinned:
`chat_config::tests::the_mode_layers_follow_the_original_order_and_quirk`).

R-CFG-8 (lane t3) the feature switches `config.config().features`: `compact: false` -> no
automatic or manual compaction (`/compact` answers that it is off); `rewind: false` -> no
checkpoints, `/rewind` and `/fork` off; `subagent: false` -> Agent is not offered; `skill:
false` -> Skill not offered; `mcp` is lane t2's (R-CFG-14). Memory (the coordinator's answer in
BRIEF-4): the original's defaults are `features.memory: true` and `memory.use: true` (pinned,
`config_probe.ts` line `defaults`). The built-in memory is turned off only when
`config.memory_explicitly_off()` (a configuration file set either to false; a default never turns
it off); then the screen shows `config.memory_off_notice()` as one notice row at start, e.g.
`config: features.memory is false, so the built-in memory is off` or `config: features.memory and
memory.use are false, so the built-in memory is off` (`config.memory_switches_off()` names the
keys). Test: `chat_config::tests::the_memory_is_explicitly_off_only_when_a_file_says_false`
gives the cases; the screen's test: a scratch user file `{"features":{"memory":false}}` starts
without the memory tools and with that notice row. Test per switch: a scratch user file with the switch false and the offered tool
list / command answer.

R-CFG-9 (lane t3: the endpoint client in `chat_client.rs` / `chat_agent.rs`) `modelStream.
idleTimeoutMs` (default 600000) is the stream's idle timeout; `network.timeout` (default 180000,
`ZCODE_HTTP_TIMEOUT` / `ZCODE_TIMEOUT`) the request timeout; `network.httpProxy`,
`network.noProxy`, `network.caCertFile` (`ZCODE_HTTP_PROXY`, `ZCODE_NO_PROXY`,
`ZCODE_AGENT_CA_CERT`) the proxy and the extra CA; `toolConcurrency.maxConcurrency` (default 10,
`ZCODE_MAX_TOOL_CONCURRENCY`) the number of tool calls of one step run at once. Test: a scratch
user file with `{"modelStream":{"idleTimeoutMs":1000}}` and a stand-in server on 127.0.0.1 that
stalls: the turn ends with the original's idle-timeout error after about 1 s (its text pinned
by lane t3 with a probe; lane t4 did not pin it).

R-CFG-10 (lane t3: `chat_view`, `chat::run`) `ui.theme` (`auto` | `dark` | `light`) picks the
theme when `--theme` was not typed (`auto`: today's default); `ui.locale` is the screen language
when the screen gains other languages (today English; a notice when the setting names another
supported locale). `/locale <tag>` saves with `config.save_locale(locale: UiLocale) ->
Result<UiLocalePatchResult { locale, path }, String>` (the original's `setLocale` without an app:
`updateUiLocaleInFileConfig(getDefaultConfigPath(), locale)`; the user file's other keys kept,
mode 0600, a trailing newline; a broken file is kept and refused with `Unable to parse config
file as JSON: <path>`; no marker). Pinned: 4 cases of `model_save_probe.ts` part 2
(`the_locale_save_writes_what_the_original_writes`).

R-CFG-11 (lane t3: `chat::turn_instructions`, answer 7) after the screen's home file
(`~/CLAUDE.md` or `~/AGENTS.md`, unchanged and first), the original's instruction files:
`<data root>/AGENTS.md` (`~/.zcodium/AGENTS.md`), then the nearest `AGENTS.md` from the working
directory up to the project root, as the original's user-instructions loader reads them (lane t3
pins the lookup with a probe on the original). Test: a scratch home with `.zcodium/AGENTS.md` and
a workspace `AGENTS.md`: the turn's instruction message holds both after the home file.

R-CFG-12 (lane t3: profiles and subagents, answer to R-PROF-1) `ChatSession::with_agent_profiles(
config.storage_dir())` instead of `default_agent_storage_root()` (the original's
`resolvePath(config.storage.dir)`); the subagent port resolves a profile's model with
`resolve_subagent_selection(.., resolve_selection: Some(&|s| config.resolve_selection(s)))`, the
parent selection is `config.session_selection()` (the screen's own endpoint is `polybius/<model>`,
resolved by `resolve_selection` to itself), and a child runs on `config.endpoint_for(&selection)`
(base URL, key, model id, window, limit, reasoning rule). Test: llama example + override
`--base-url http://127.0.0.1:9/v1`: a profile with `model: local/m1` and `thoughtLevel:
disabled` runs its child against `http://127.0.0.1:8080/v1` with model `m1`; `model: local/nope`
fails `Cannot start subagent: Model unavailable / 模型不存在或不可用
[reason=model-not-found; selection=local/nope]` (the original's text, zc-core).

R-CFG-13 (lane t3; R-CFG-3 and R-CFG-4 answered, the writer BUILT) `/model` and `/effort`: the
list is `config.registry_models()` with each model's `endpoint_for(..).reasoning.levels`;
choosing a model switches the session's endpoint to `endpoint_for(selection)`; `/effort <level>`
checks the level against `reasoning.levels` (`reasoning-level-not-supported` otherwise). After a
successful switch, as the original's `rememberCurrentModelSelection`
(`cli/src/command-center/model-selection.ts`): when the current model or level is missing, append
`chat_config::selection_save_warning(chat_config::SELECTION_INCOMPLETE_MESSAGE)` to the answer;
else call `config.save_default_selection(Some(&ModelSelection { provider_id, model_id, options:
Some(ModelSelectionOptions { reasoning_level: Some(level) }) })) -> Result<Option<ModelSelection>,
String>` and on `Err(message)` append `chat_config::selection_save_warning(&message)` (the
original's text: `\nWarning: The current selection is active, but could not be saved as the
default for new sessions: <message>`). The switch itself stays successful. The writer is the
original's chain (lock, legacy import of the in-memory layer when the file is missing, strict
validation, canonical encoding, temporary file and rename, mode 0600, no marker); pinned byte for
byte by 12 cases / 72 printout lines of `lanes/t4/model_save_probe.ts`
(`the_selection_save_writes_what_the_original_writes`). The loaded `ScreenConfig` does not change
by a save (the next start reads the file); the session keeps its switched endpoint. Note for the
screen: the selection to save must be a registry model's (`provider/model` of `endpoint_for`);
the screen's own endpoint (`polybius/<id>`) is not a provider of the personal file, and the
original would save such a selection as given (case `nothing`): lane t3 decides whether `/model`
offers the own endpoint at all.

### Lane t2 (`crates/polybius/src/chat_mcp.rs`, `chat_store.rs`)

R-CFG-14 (lane t2: `chat_mcp::McpServers::load`) drop the own reader of `features.mcp` and
`mcp.servers`: take `config.config().features.mcp` (enabled), `config.config().mcp.servers`
(the merged servers: user shadows project, project stdio `cwd` resolved, as the original's
`createConfig` gives them) and `config.sources().mcp.server_sources[name]`
(`McpServerConfigSource::{User, Project, ..}`; the project file of a server is
`config.sources().project.paths`), and the MCP diagnostics are already among
`config.notices()` (`config_mcp_server_invalid`). Test: the existing `chat_mcp` tests with the
scratch homes, loading through `ScreenConfig::load` instead of `McpServers::load`, give the same
servers, sources and enabled flag.

R-CFG-15 (lane t2: `chat_store::session_db_path`) drop the own reader of
`storage.sessionDbPath`, `ZCODE_SESSION_DB_PATH` and `ZCODE_SESSION_DB`: take
`config.session_db_path()` (the merged value, relative paths resolved against the working
directory, `~/` against home). Test: the existing `session_db_path` cases through
`ScreenConfig::load` (user file, project file, both variables, the later one winning) give the
same paths.

### Coordinator (BRIEF-4 part 2)

R-CFG-17 (coordinator: ledger) `ledger/port.tsv` row 1254 (`core/src/runtime/methods/config.ts`
-> `crates/zc-core/src/runtime/methods/config.rs`) says `todo`; the file is ported as host-trait
functions with 8 tests (`lanes/t4/STATUS.md` 20). The status word is the coordinator's to set
(ported in part: the plain accessors and one-line delegations wait for the runtime struct,
`runtime/internal.rs`).

R-CFG-18 (coordinator: whoever ports `crates/zc-core/src/runtime/helpers/project.rs`)
`getProjectId` of the runtime is `projectIdFromDirectory(workspaceRoot)`
(`core/src/runtime/helpers/project.ts`: `slugify`, slice 80 UTF-16 units, `proj_` prefix,
`default` when empty). Its pinned port exists as lane t2's mirror
`polybius::chat_store::{slugify, project_id_from_directory}`; zc-core cannot call polybius. Move
that code to its home `runtime/helpers/project.rs` (with lane t2's tests) so the runtime and the
screen share one implementation.

## 2026-12-02 (BRIEF-5: the answers to R-T3-CFG-2, R-T3-CFG-3, R-T2-CFG-1, R-T2-HOME-2)

All four are built in `crates/polybius/src/chat_config.rs` (STATUS 21); no signature changed.

R-CFG-19 (lane t3: `chat.rs` `endpoint_network`) the stream idle limit. Replace the comparison
with 600,000 by `config.model_stream_idle_timeout_set()`: true when the user file, a project file
or a variable states `modelStream.idleTimeoutMs` with a valid value and no later layer replaced
the `modelStream` object (pinned: a stated 600000 is true; user 600000 + project `modelStream: {}`
is false; an invalid user value drops the user file: false). Then apply
`config.config().model_stream.idle_timeout_ms`. Test: a scratch user file
`{"modelStream":{"idleTimeoutMs":600000}}` gives the endpoint a 600,000 ms idle limit; no file
gives none. The general form is `config.key_source(&["modelStream", "idleTimeoutMs"])`
(`ConfigKeySource::{Default, UserFile, ProjectFile, Environment, ScreenVariable, CommandLine}`).

R-CFG-20 (lane t3: `/locale`) nothing to change in the call: `config.save_locale(locale)` now
writes `config.locale_config_path()` (the original's `getLocaleConfigPath`: the project file
that declares `ui.locale`, else the user file) and `UiLocalePatchResult::path` names it for the
answer's `Config: <path>`. A test of lane t3 that expects the user file while a scratch project
file declares `ui.locale` would now see the project file (as the original).

R-CFG-21 (lane t2: `chat_mcp.rs`) the second project pass can go: `config.project_mcp_file()`
is the last loaded project file with an own `mcp` object (`None` without one), pinned by section
M of `lanes/t4/config_sources_probe.ts` (an empty `mcp: {}` in a deeper file is that file).

R-CFG-22 (lanes t2 and t3: `chat_mcp::McpServers::load`, `chat.rs` `run`) no home at all: when
neither `HOME` nor the passwd entry gives a home (`zc_libs::fsx::home_dir()` is `None`), load
with `ScreenConfig::load_without_home(&inputs)` (it ignores `inputs.home`). It reads no file
under a home; `sources().user` carries one `config_file_invalid` diagnostic with
`chat_config::NO_HOME_FAILURE` (node's text, equal to `chat_store::HOMEDIR_FAILURE`) for
`~/.zcodium/cli/config.json`, also among `notices()`; `home_dir()` is `None`; `try_storage_dir()`
and `try_session_db_path()` return that text for a `~/` path; both saves return it when they
would write under the home. `McpServers::load` can then build from `from_config` of that value
instead of its own no-home diagnostic.

R-CFG-23 (coordinator) part 5 of BRIEF-5: R-CFG-16 needs `crates/zc-provider-node` in
`guard-manifest/lanes/t4.files` (the personal repository's JSON syntax error wording). Not
given; the mapping in `save_default_selection` stays as it is.
