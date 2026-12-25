//! The configuration of the chat screen: the files, variables and options of the original, read
//! once into one value ([`ScreenConfig`]) the screen and its parts ask. Lane t4.
//!
//! What it reads (loading never writes; no network; the three saves below write only on an
//! explicit action of the user):
//! - The original's configuration through `zc_adapters::config::create_config`: defaults, the user
//!   file `~/.polybius/cli/config.json`, the project files (`zcode.json`, `.zcode/config.json`
//!   from the nearest `.git` down to the working directory), the `ZCODE_*` variables, then the
//!   screen's layers (the coordinator's answer 1 of `lanes/t4/BRIEF-2.md`): `POLYBIUS_MODE` just
//!   above `ZCODE_*`, the screen's command line last. Both screen layers name only
//!   `permission.mode`, so they travel as the one command line patch (`cliOverrides`), the later
//!   winning; the original's object-replacement quirk applies to them as to `--mode` in the
//!   original: a layer that names `permission` replaces the whole `permission` object of the
//!   files (`zc_adapters::config::config_merger`).
//! - The model side, as the original's CLI builds it (`bootstrap/src/app/
//!   process-provider-registry-runtime.ts`, `runtime-config.ts`): the built-in provider release
//!   (`zcode-builtin.json`: 13 templates and the model rules, DATA only), the personal provider
//!   file (`ZCODE_PERSONAL_PROVIDER_CONFIG_FILE`, else `<data base>/.polybius/v2/
//!   provider_config.json`, data base `ZCODIUM_DATA_BASE_DIR` / legacy `ZCODE_DATA_BASE_DIR`,
//!   else the home directory), and, while that file does not exist, the legacy `provider` /
//!   `model` keys of the user file imported IN MEMORY
//!   (`zc_bootstrap::app::legacy_cli_personal_provider_config_importer`). The layers are
//!   resolved by `zc_provider`'s resolver and registry; selections are resolved by the original's
//!   facade (`zc_provider_node::model_selection_facade`), the initial one by
//!   `resolve_initial_model_selection`.
//! - Overrides: `--base-url`, `--model` (given as [`ScreenCommandLine`]), `POLYBIUS_BASE_URL`,
//!   `POLYBIUS_MODEL`: with any of them the screen talks to that endpoint exactly as before this
//!   module existed ([`ScreenModel::Override`]); with none and no configured model, to the build's
//!   default URL ([`ScreenModel::Default`]). `POLYBIUS_API_KEY` is the key of those two.
//!
//! Every expected value of the tests was printed by the original (`lanes/t4/model_side_probe.ts`,
//! `lanes/t4/config_probe.ts`).
//!
//! The saves (the coordinator's answers to R-CFG-3 and R-CFG-4, `lanes/t4/BRIEF-4.md`):
//! - [`ScreenConfig::save_default_selection`] (`/model`, `/effort`): the original's
//!   `saveDefaultModelSelection` chain (`NodeModelSelectionConfigRepository::
//!   save_configured_default` over `NodePersonalProviderConfigRepository`: file lock, canonical
//!   encoding, temporary file and rename, mode 0600). On a home without the personal file the
//!   repository's legacy import is the in-memory personal layer of this load, so the first save
//!   writes the whole layer (the legacy import plus the new choice), which is the file the
//!   original holds after the same steps.
//! - [`ScreenConfig::save_locale`] (`/locale`): `update_ui_locale_in_file_config` on the file of
//!   the original's `getLocaleConfigPath` (the project file that declares `ui.locale`, else the
//!   user file).
//!
//! Added for the other lanes (`lanes/t4/BRIEF-5.md`): [`ScreenConfig::key_source`] (which layer
//! set a key; the original's port answers `system` for every key), [`ScreenConfig::
//! project_mcp_file`], and [`ScreenConfig::load_without_home`] (the original does not start
//! without a home; the screen loads without the files under it).
//! - NEITHER writes the data root marker `.polybius-root.json`, and nothing here moves, renames or
//!   adopts a data root: the save creates `~/.polybius/...` without a marker, as the session store
//!   creates `~/.polybius/cli/db` (option c of R-CFG-3, until the user decides the marker).
//!
//! Differences from the original (each one decided or forced, see `lanes/t4/STATUS.md` 18):
//! - Loading never writes: no personal file from the legacy import, no normalization rewrite of
//!   the personal file, no lock file, no data root marker, no retired-provider migration write
//!   (the original's `retired-zhipu-provider-migration` rewrites the personal file; not applied
//!   here). The original writes the imported layer at its start; here it is written by the
//!   first save only.
//! - The legacy import a save writes is the layer read at load; the original re-reads the user
//!   file under the lock (identical unless the user file changed between the start and the save).
//! - A broken personal file degrades to the empty layer in memory, as the original's repository
//!   does; the recovery event, which the original only logs, is a notice here (answer 8).
//! - No account layer: the account overlay is the original's fail-closed snapshot (no login, no
//!   credential store, answer 6); providers with account access never become usable.
//! - The built-in catalog is the original's minus ten of its 23 templates, those of Chinese
//!   vendors, with their model rules and the rules for their addresses: the plan the owner
//!   approved on 2026-11-24 does not port their presets, and no connection to them is wanted. The
//!   rules that match a model's name alone stay (they serve any host of that model). A key stored
//!   for a removed template gives no provider (`missing-template`, as the original says of an
//!   unknown one: `lanes/t18/builtin_catalog_probe.ts`).
//! - The built-in release is the bundled one ([`BUNDLED_BUILTIN_RELEASE`]), an input ([`ScreenConfigInputs::builtin_release`]) or the file named by
//!   `ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE` / `ZCODE_BUILTIN_PROVIDER_CONFIG_FILE`; never
//!   downloaded. Without a readable release no configured model can be completed (pinned: the
//!   original's registry refuses the personal model as well), which is one notice.
//! - Diagnostics, the recovery events, the legacy import's errors and the registry's issues of
//!   personal providers are notice texts (the original logs them).
//! - The two switches that would download the official client configuration and marketplace
//!   (`ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG=1`, `ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE=1`) are
//!   answered with a notice that this build does not do it (answer 6).
//! - The screen's own endpoint takes part in selections as the provider id `polybius`
//!   (`chat_session::PROVIDER_ID`) when it is the override or the default.

use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_adapters::config::config_factory::{
    ConfigLayer, ConfigSources, config_key_source_layers, create_config_with_layers,
};
use zc_adapters::config::file_config_adapter::{
    UiLocalePatchResult, js_json_parse, update_ui_locale_in_file_config,
};
use zc_adapters::config::schema::{
    ConfigDiagnostic, ConfigDiagnosticCode, ConfigDiagnosticSeverity,
};
use zc_adapters::config::{
    ConfigFactoryOptions, ConfigPortImpl, get_default_config_path, resolve_path,
};
use zc_bootstrap::app::legacy_cli_personal_provider_config_importer::read_legacy_cli_personal_provider_config;
use zc_contracts::config::index::ConfigScope;
use zc_contracts::config::{RuntimeConfig, UiLocale};
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_option_map::{
    ModelOptionMapSpec, ModelOptionMapSpecs, ModelOptionValues, compile_model_option_maps,
};
use zc_provider::config::model_config::ModelConfigRules;
use zc_provider::config::provider_config::{ProviderApiType, ProviderConfigMap};
use zc_provider::config::schema_validation::ProviderConfigError;
use zc_provider::config_service::ProviderConfigLayerUpdate;
use zc_provider::facades::{
    ModelSelectionFacade, ModelSelectionViewInput, ProviderRegistryFacadeSource,
};
use zc_provider::model_selection_config::{
    InitialModelSelectionResolution, ResolveInitialModelSelectionInput,
    resolve_initial_model_selection,
};
use zc_provider::registry::{ProviderRegistry, ProviderRegistryView};
use zc_provider::registry_service::{
    ProviderRegistryServiceChangedEvent, ProviderRegistryServiceSnapshot,
    ProviderRegistrySourceRevisions,
};
use zc_provider::resolver::{
    Provider, ProviderConfigResolver, ProviderConfigResolverInput, RegistryProviderAccessObject,
};
use zc_provider::sources::{
    ProviderConfigSnapshot, Subscription, create_fail_closed_account_provider_config_snapshot,
};
use zc_provider_node::model_selection_config_repository::{
    NodeModelSelectionConfigRepository, NodeModelSelectionConfigRepositoryOptions,
};
use zc_provider_node::model_selection_facade::create_node_model_selection_facade;
use zc_provider_node::personal_provider_config_repository::{
    ImportLegacy, NodePersonalProviderConfigRepository,
    NodePersonalProviderConfigRepositoryOptions, PollingIntervalMs,
};
use zc_provider_node::provider_config_file_codec::{
    ProviderNodeError, decode_provider_config_file,
};
use zc_provider_node::runtime_paths::{
    PERSONAL_PROVIDER_CONFIG_FILE_NAME, ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE_ENV,
    ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV, ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV,
};
use zc_provider_node::zcode_builtin_release::{ZCodeBuiltinRelease, decode_zcode_builtin_release};
use zc_rt::CancelToken;
use zc_shared::model_selection::{EffectiveModelSelectionResult, ModelSelection};

use crate::chat::DEFAULT_BASE_URL;
use crate::chat_session::PROVIDER_ID;

/// The original's failure of a turn whose model cannot be created
/// (`core/src/runtime/methods/turn.ts` `MODEL_CREATION_FAILED_MESSAGE`).
pub const MODEL_CREATION_FAILED_MESSAGE: &str = "Model creation failed";

/// The original's built-in provider release (`config/provider/zcode-builtin.json`) without the
/// templates of Chinese vendors (see the differences above), bundled as DATA: 13 provider
/// templates and the model rules, made by `lanes/t18/builtin_catalog.jq`. None of
/// its providers is contacted unless the user stored a key for it and selected one of its
/// models (answer 6 of `lanes/t4/BRIEF-2.md`).
pub const BUNDLED_BUILTIN_RELEASE: &str = include_str!("zcode_builtin.json");

/// The reason a configured model cannot run when the release named by
/// `ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE` / `ZCODE_BUILTIN_PROVIDER_CONFIG_FILE` (or given
/// as [`ScreenConfigInputs::builtin_release`]) could not be read or decoded (its own notice
/// names the file and the error).
pub const BUILTIN_RELEASE_UNREADABLE: &str = "provider configuration: the built-in provider definitions could not be read, so no configured model can be completed";

/// The original's failure when no home directory exists (no `HOME`, no passwd entry): node's
/// `os.homedir()` error, the production original being a node single executable (pinned:
/// `lanes/t4/config_sources_probe.ts` in no-home mode, line `H.homedir.node`; bun's own text is
/// `ENOENT: no such file or directory, uv_os_homedir`). The original does not start then (its
/// data-root module calls `homedir()` when it is imported, line `H.cli.start`: exit status 1);
/// [`ScreenConfig::load_without_home`] loads without a home instead and names this text where a
/// home would be needed.
pub const NO_HOME_FAILURE: &str =
    "A system error occurred: uv_os_homedir returned ENOENT (no such file or directory)";

/// The user file as the original names it before `~` is expanded (`DEFAULT_BASE_DIR` +
/// `DEFAULT_CONFIG_FILE`), the file of the no-home diagnostic.
pub const USER_FILE_UNEXPANDED: &str =
    concat!("~/", zc_shared::data_root_dir_name!(), "/cli/config.json");

/// The personal provider file before `~` is expanded, named when no home and no data base
/// variable locate it.
const PERSONAL_FILE_UNEXPANDED: &str = concat!(
    "~/",
    zc_shared::data_root_dir_name!(),
    "/v2/provider_config.json"
);

/// The layer that set a key of the configuration ([`ScreenConfig::key_source`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigKeySource {
    /// No layer states it, or every layer that does was replaced: the original's default.
    Default,
    /// The user file (its path).
    UserFile(String),
    /// A project file (its path).
    ProjectFile(String),
    /// The `ZCODE_*` variables.
    Environment,
    /// `POLYBIUS_MODE` (the screen's variable layer).
    ScreenVariable,
    /// The screen's command line (`--mode`, `--yolo`).
    CommandLine,
}

/// The official download switches of the original (`OFFICIAL_SERVICE_ENV_KEYS`).
const OFFICIAL_SWITCHES: [(&str, &str); 2] = [
    (
        "ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE",
        "the official plugin marketplace",
    ),
    (
        "ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG",
        "the official client configuration",
    ),
];

/// The screen's command line, parsed by the screen (`chat::parse_args`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScreenCommandLine {
    /// `POLYBIUS_MODE`, parsed (the layer just above `ZCODE_*`).
    pub env_mode: Option<CollaborationMode>,
    /// `--mode` (or `--yolo` as the screen maps it), parsed (the command line, last).
    pub mode: Option<CollaborationMode>,
    /// `--base-url`.
    pub base_url: Option<String>,
    /// `--model`.
    pub model: Option<String>,
}

/// What [`ScreenConfig::load`] reads.
#[derive(Debug, Clone, Default)]
pub struct ScreenConfigInputs {
    /// The home directory `~` stands for.
    pub home: String,
    /// The working directory of the screen.
    pub working_directory: String,
    /// The environment, in the order the process enumerates it.
    pub env: Vec<(String, String)>,
    /// The screen's options.
    pub command_line: ScreenCommandLine,
    /// A built-in provider release (`zcode-builtin.json`) as JSON text in place of the bundled
    /// one; `None` (the screen): [`BUNDLED_BUILTIN_RELEASE`]. The two
    /// `ZCODE_BUILTIN_PROVIDER_*` variables win over both.
    pub builtin_release: Option<String>,
}

/// How a model declaration turns a reasoning level and an output limit into request fields:
/// the model's option maps (restricted CEL, `zc-option-map`), evaluated by the request builder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReasoningRule {
    /// The levels the model publishes (`optionSpecs.reasoningLevel.values`).
    pub levels: Vec<String>,
    /// The selected level (the selection's `options.reasoningLevel`).
    pub level: Option<String>,
    /// `optionSpecs.reasoningLevel.map`.
    pub level_map: String,
    /// `optionSpecs.maxOutputTokens.map`.
    pub max_output_tokens_map: String,
}

/// What the screen needs to talk to one server.
#[derive(Clone, PartialEq)]
pub struct ScreenEndpoint {
    /// The provider id (`polybius` for the screen's own endpoint).
    pub provider_id: String,
    /// The model id the request names (`None`: the screen's own endpoint without `--model`).
    pub model_id: Option<String>,
    /// The base URL (`api.baseUrl`).
    pub base_url: String,
    /// The key (`access.apiKey`, or `POLYBIUS_API_KEY` for the screen's own endpoint).
    pub api_key: Option<String>,
    /// The wire protocol (`api.type`; chat completions for the screen's own endpoint).
    pub api_type: ProviderApiType,
    /// The provider's own request headers (`api.headers`), in declaration order.
    pub headers: Vec<(String, String)>,
    /// `properties.contextWindow` of a configured model.
    pub context_window: Option<u64>,
    /// `optionSpecs.maxOutputTokens.max` of a configured model.
    pub max_output_tokens: Option<u64>,
    /// The reasoning rule of a configured model.
    pub reasoning: Option<ReasoningRule>,
}

/// What a debug text says of a secret: whether it is there.
pub(crate) fn presence(secret: &Option<String>) -> &'static str {
    match secret {
        Some(_) => "present",
        None => "absent",
    }
}

impl fmt::Debug for ScreenEndpoint {
    /// Of the key only whether it is there; the address is cut.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScreenEndpoint")
            .field("provider_id", &self.provider_id)
            .field("model_id", &self.model_id)
            .field(
                "base_url",
                &zc_net::url::address_for_message(&self.base_url),
            )
            .field("api_key", &presence(&self.api_key))
            .field("api_type", &self.api_type)
            .field("headers", &self.headers.len())
            .field("context_window", &self.context_window)
            .field("max_output_tokens", &self.max_output_tokens)
            .field("reasoning", &self.reasoning)
            .finish()
    }
}

/// The output budget of a normal request whose model declares none
/// (`core/src/runtime/methods/model-token-limits.ts` `DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS`).
pub const DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS: u64 = 32_000;

impl ScreenEndpoint {
    /// R-CFG-2: the request body fields of a normal request, as the original's
    /// `createModelOptionMapFetch` patches them in (`adapters/src/model/model-option-map-fetch.ts`):
    /// the model's two option maps (restricted CEL) applied to `{}` with the selected reasoning
    /// level and the normal request's output budget (`resolveNormalRequestMaxOutputTokens`: the
    /// declared `optionSpecs.maxOutputTokens.max`, else 32000). Empty for the screen's own
    /// endpoint (no reasoning rule: nothing is added). Fails as the original fails: a configured
    /// model without a level (`reasoningLevel requires an effective value`), a map that does not
    /// compile or evaluate, two maps writing the same path.
    pub fn option_fields(&self) -> Result<Map<String, Value>, String> {
        self.option_fields_with(
            self.max_output_tokens
                .filter(|max| *max > 0)
                .unwrap_or(DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS),
        )
    }

    /// [`ScreenEndpoint::option_fields`] with the step's own output budget (the original caps it
    /// per step by the remaining context window, `resolveModelStepMaxOutputTokens`; the caller
    /// passes that value).
    pub fn option_fields_with(&self, max_output_tokens: u64) -> Result<Map<String, Value>, String> {
        let Some(rule) = &self.reasoning else {
            return Ok(Map::new());
        };
        let maps = compile_model_option_maps(&ModelOptionMapSpecs {
            reasoning_level: ModelOptionMapSpec {
                map: rule.level_map.clone(),
            },
            max_output_tokens: ModelOptionMapSpec {
                map: rule.max_output_tokens_map.clone(),
            },
        })
        .map_err(|error| error.to_string())?;
        maps.apply(
            &Map::new(),
            &ModelOptionValues {
                reasoning_level: rule.level.clone(),
                max_output_tokens,
            },
        )
        .map_err(|error| error.to_string())
    }
}

/// The model the screen starts with.
#[derive(Debug, Clone, PartialEq)]
pub enum ScreenModel {
    /// `--base-url`, `--model`, `POLYBIUS_BASE_URL` or `POLYBIUS_MODEL`: the screen's own
    /// endpoint, as before the configuration was read.
    Override(ScreenEndpoint),
    /// The configuration's initial selection (`resolveInitialModelSelection`).
    Configured {
        /// The selection, with its reasoning level.
        selection: ModelSelection,
        /// Where it came from: `configured-default` or `registry-fallback`.
        source: &'static str,
        /// Its endpoint.
        endpoint: ScreenEndpoint,
    },
    /// Nothing is configured: the build's default URL, as before.
    Default(ScreenEndpoint),
    /// The configuration declares providers or a default model and none can run: the original
    /// fails every turn with [`MODEL_CREATION_FAILED_MESSAGE`].
    Unusable {
        /// Why, one text per issue (also among the notices).
        reasons: Vec<String>,
    },
}

/// Where the personal layer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonalLayerOrigin {
    /// The personal provider file.
    File,
    /// The legacy keys of the user file, imported in memory.
    LegacyImport,
    /// The personal file exists but could not be used (empty layer, a notice).
    Invalid,
    /// Neither file declares anything.
    Empty,
}

/// The source of the facade: one fixed snapshot (the screen reads its files once).
struct FixedRegistrySource {
    snapshot: Arc<ProviderRegistryServiceSnapshot>,
}

impl ProviderRegistryFacadeSource for FixedRegistrySource {
    fn get_snapshot(&self) -> Option<Arc<ProviderRegistryServiceSnapshot>> {
        Some(self.snapshot.clone())
    }

    fn get_view(&self) -> Arc<ProviderRegistryView> {
        self.snapshot.registry.clone()
    }

    fn refresh(
        &self,
        _reason: &str,
        _cancel: &CancelToken,
    ) -> Result<Arc<ProviderRegistryServiceSnapshot>, ProviderConfigError> {
        Ok(self.snapshot.clone())
    }

    fn on_did_change(
        &self,
        _listener: Arc<dyn Fn(&ProviderRegistryServiceChangedEvent) + Send + Sync>,
    ) -> Subscription {
        Subscription::noop()
    }
}

/// The model side: the registry snapshot and the original's selection facade over it.
struct ModelSide {
    snapshot: Arc<ProviderRegistryServiceSnapshot>,
    facade: ModelSelectionFacade,
    configured_default: Option<ModelSelection>,
    initial: InitialModelSelectionResolution,
    personal_origin: PersonalLayerOrigin,
    personal_file: String,
    /// False when no home and no variable locate the personal file (`personal_file` is then
    /// the unexpanded name and nothing was read).
    personal_file_known: bool,
    builtin_loaded: bool,
    save_import: SaveImport,
}

/// The one loaded configuration of the screen.
pub struct ScreenConfig {
    home: String,
    home_known: bool,
    working_directory: String,
    config: RuntimeConfig,
    config_json: Value,
    sources: ConfigSources,
    layers: Vec<ConfigLayer>,
    /// What the command line layer stands for (`--mode` given, else `POLYBIUS_MODE`).
    command_line_source: ConfigKeySource,
    port: Arc<ConfigPortImpl>,
    mode_given: bool,
    notices: Vec<String>,
    model_side: ModelSide,
    model: ScreenModel,
    own_endpoint: ScreenEndpoint,
}

fn env_value<'a>(env: &'a [(String, String)], name: &str) -> Option<&'a str> {
    env.iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// A screen variable: set when not blank (`chat::parse_args`), the value as given.
fn screen_variable(env: &[(String, String)], name: &str) -> Option<String> {
    env_value(env, name)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
}

/// JavaScript `trim()` of a variable, `None` when blank.
fn trimmed_variable(env: &[(String, String)], name: &str) -> Option<String> {
    env_value(env, name)
        .map(|value| value.trim_matches(zc_json::number::is_js_whitespace))
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// One line per issue list: zod's pretty-printed issues compacted.
fn one_line(text: &str) -> String {
    text.lines().map(str::trim).collect::<Vec<_>>().join(" ")
}

fn diagnostic_notice(diagnostic: &ConfigDiagnostic) -> String {
    match &diagnostic.file_path {
        Some(path) => format!("config {path}: {}", diagnostic.message),
        None => format!("config: {}", diagnostic.message),
    }
}

fn provider_node_error_text(error: &ProviderNodeError) -> String {
    match error {
        ProviderNodeError::UnsupportedProviderConfigVersion(error) => {
            format!("UnsupportedProviderConfigVersionError: {error}")
        }
        ProviderNodeError::Config(ProviderConfigError::Schema(error)) => {
            format!("ZodError: {}", one_line(&error.message()))
        }
        ProviderNodeError::Config(error) => format!("Error: {error}"),
    }
}

fn empty_layer() -> ProviderConfigLayerUpdate {
    ProviderConfigLayerUpdate {
        providers: ProviderConfigMap::empty(),
        provider_templates: None,
        models: ModelConfigRules::empty(),
        provider_order: Some(Vec::new()),
        default_model_selection: None,
    }
}

/// `readExternalEnvVar(env, "ZCODE_DATA_BASE_DIR") ?? homedir()`, its deprecation as a notice;
/// `None` when neither the variable nor a home names one.
fn data_base_dir(
    env: &[(String, String)],
    home: Option<&str>,
    notices: &mut Vec<String>,
) -> Option<String> {
    if let Some(value) = trimmed_variable(env, "ZCODIUM_DATA_BASE_DIR") {
        return Some(value);
    }
    if let Some(value) = trimmed_variable(env, "ZCODE_DATA_BASE_DIR") {
        notices.push(
            "[env] \u{73af}\u{5883}\u{53d8}\u{91cf} ZCODE_DATA_BASE_DIR \u{5df2}\u{66f4}\u{540d}\u{4e3a} ZCODIUM_DATA_BASE_DIR\u{ff0c}\u{65e7}\u{540d}\u{672c}\u{7248}\u{672c}\u{4ecd}\u{517c}\u{5bb9}\u{ff0c}\u{8bf7}\u{5c3d}\u{5feb}\u{8fc1}\u{79fb}"
                .to_string(),
        );
        return Some(value);
    }
    home.map(str::to_string)
}

/// The built-in release: the bundled-file variable, the file variable, the input, then the
/// bundled release.
fn load_builtin_release(
    inputs: &ScreenConfigInputs,
    notices: &mut Vec<String>,
) -> Option<ZCodeBuiltinRelease> {
    let named = trimmed_variable(&inputs.env, ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE_ENV)
        .or_else(|| trimmed_variable(&inputs.env, ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV));
    let (origin, text) = match &named {
        Some(path) => match std::fs::read(path) {
            Ok(bytes) => (path.clone(), String::from_utf8_lossy(&bytes).into_owned()),
            Err(error) => {
                notices.push(format!("built-in provider file {path}: {error}"));
                return None;
            }
        },
        None => (
            "the build's built-in provider definitions".to_string(),
            inputs
                .builtin_release
                .clone()
                .unwrap_or_else(|| BUNDLED_BUILTIN_RELEASE.to_string()),
        ),
    };
    let value = match js_json_parse(&text) {
        Ok(value) => value,
        Err(message) => {
            notices.push(format!(
                "built-in provider file {origin}: SyntaxError: {message}"
            ));
            return None;
        }
    };
    match decode_zcode_builtin_release(&value) {
        Ok(release) => Some(release),
        Err(error) => {
            notices.push(format!(
                "built-in provider file {origin}: {}",
                provider_node_error_text(&error)
            ));
            None
        }
    }
}

/// What a save's repository imports when the personal file does not exist at the save: the
/// in-memory personal layer of the load, or the legacy import's error message (the original's
/// import throws it and the save fails).
type SaveImport = Result<Option<ProviderConfigLayerUpdate>, String>;

/// The personal layer, read only: the file when it exists (a broken one is the empty layer and a
/// notice, as the original's repository recovers), else the legacy import in memory. Also what a
/// later save imports when the file is missing then.
fn load_personal_layer(
    personal_file: &str,
    home: Option<&str>,
    notices: &mut Vec<String>,
) -> (ProviderConfigLayerUpdate, PersonalLayerOrigin, SaveImport) {
    match std::fs::read(personal_file) {
        Ok(bytes) => {
            let decoded = js_json_parse(&String::from_utf8_lossy(&bytes))
                .map_err(|message| format!("SyntaxError: {message}"))
                .and_then(|value| {
                    decode_provider_config_file(&value)
                        .map_err(|error| provider_node_error_text(&error))
                });
            match decoded {
                Ok(update) => (update.clone(), PersonalLayerOrigin::File, Ok(Some(update))),
                Err(text) => {
                    notices.push(format!("personal provider file {personal_file}: {text}"));
                    (empty_layer(), PersonalLayerOrigin::Invalid, Ok(None))
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Without a home the legacy keys of the user file cannot be read: nothing to import.
            let Some(home) = home else {
                return (empty_layer(), PersonalLayerOrigin::Empty, Ok(None));
            };
            let legacy_file = get_default_config_path(home);
            match read_legacy_cli_personal_provider_config(Some(&legacy_file), home) {
                Ok(Some(update)) => (
                    update.clone(),
                    PersonalLayerOrigin::LegacyImport,
                    Ok(Some(update)),
                ),
                Ok(None) => (empty_layer(), PersonalLayerOrigin::Empty, Ok(None)),
                Err(error) => {
                    notices.push(format!(
                        "legacy provider import {legacy_file}: {}",
                        one_line(&error.to_string())
                    ));
                    (
                        empty_layer(),
                        PersonalLayerOrigin::Invalid,
                        Err(error.message()),
                    )
                }
            }
        }
        Err(error) => {
            notices.push(format!(
                "personal provider file {personal_file}: Error: {error}"
            ));
            (empty_layer(), PersonalLayerOrigin::Invalid, Ok(None))
        }
    }
}

/// The registry snapshot the original's registry service would publish for these layers, built
/// on the calling thread (`ProviderConfigService::read`, `NodeProviderRegistryRuntime::start`'s
/// fail-closed account overlay, `ProviderRegistryService`'s resolution).
fn build_snapshot(
    builtin: Option<&ZCodeBuiltinRelease>,
    personal: &ProviderConfigLayerUpdate,
) -> Result<ProviderRegistryServiceSnapshot, ProviderConfigError> {
    let builtin_revision = builtin.map_or_else(
        || "zcode-builtin:none".to_string(),
        |release| format!("zcode-builtin:{}", release.revision),
    );
    let personal_revision = "personal:screen".to_string();
    let config = ProviderConfigSnapshot {
        revision: zc_json::stringify::to_string(&json!([builtin_revision, personal_revision])),
        zcode_builtin_revision: builtin_revision,
        personal_revision,
        zcode_builtin_providers: builtin
            .map(|release| release.config.providers.clone())
            .unwrap_or_else(ProviderConfigMap::empty),
        zcode_builtin_provider_templates: builtin
            .map(|release| release.config.provider_templates.clone())
            .unwrap_or_default(),
        personal_providers: personal.providers.clone(),
        zcode_builtin_model_rules: builtin
            .map(|release| release.config.model_config_rules.clone())
            .unwrap_or_else(ModelConfigRules::empty),
        personal_models: personal.models.clone(),
        personal_provider_order: Some(personal.provider_order.clone().unwrap_or_default()),
    };
    let account = create_fail_closed_account_provider_config_snapshot(&config);
    let resolution = ProviderConfigResolver::new().resolve(&ProviderConfigResolverInput {
        zcode_builtin_providers: config.zcode_builtin_providers.clone(),
        zcode_builtin_provider_templates: Some(config.zcode_builtin_provider_templates.clone()),
        personal_providers: config.personal_providers.clone(),
        zcode_builtin_model_rules: config.zcode_builtin_model_rules.clone(),
        personal_models: config.personal_models.clone(),
        account_providers: account.providers.clone(),
        account_states: account.states.clone(),
        personal_provider_order: config.personal_provider_order.clone(),
    })?;
    let registry = ProviderRegistry::new(resolution.registry_providers.clone())?.get_view();
    Ok(ProviderRegistryServiceSnapshot {
        source_revisions: ProviderRegistrySourceRevisions {
            config: config.revision.clone(),
            account: account.revision.clone(),
        },
        config: Arc::new(config),
        account: Arc::new(account),
        resolution,
        registry,
    })
}

/// The endpoint of a registry model.
fn registry_endpoint(provider: &Provider, selection: &ModelSelection) -> Option<ScreenEndpoint> {
    let model = provider
        .models
        .iter()
        .find(|model| model.model_id == selection.model_id)?;
    let provider_config = provider.config.complete();
    let model_config = model.config.complete();
    let api_key = match &provider_config.access {
        RegistryProviderAccessObject::ApiKey(access) => Some(access.api_key.clone()),
        RegistryProviderAccessObject::ZhipuAccount(_) => None,
    };
    let headers = provider_config
        .api
        .headers
        .value_ref()
        .map(|headers| {
            zc_json::stringify::js_entries(headers)
                .into_iter()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default();
    Some(ScreenEndpoint {
        provider_id: provider.provider_id.clone(),
        model_id: Some(model.model_id.clone()),
        base_url: provider_config.api.base_url.clone(),
        api_key,
        api_type: provider_config.api.type_,
        headers,
        context_window: Some(model_config.properties.context_window),
        max_output_tokens: Some(model_config.option_specs.max_output_tokens.max),
        reasoning: Some(ReasoningRule {
            levels: model_config.option_specs.reasoning_level.values.clone(),
            level: selection
                .options
                .as_ref()
                .and_then(|options| options.reasoning_level.clone()),
            level_map: model_config.option_specs.reasoning_level.map.clone(),
            max_output_tokens_map: model_config.option_specs.max_output_tokens.map.clone(),
        }),
    })
}

/// The registry's issues of the personal providers, one text each.
fn personal_issue_texts(snapshot: &ProviderRegistryServiceSnapshot) -> Vec<String> {
    let personal = &snapshot.config.personal_providers;
    let mut texts = Vec::new();
    for provider in &snapshot.resolution.resolved_providers {
        if !personal.has(&provider.provider_id) {
            continue;
        }
        for issue in &provider.provider_issues {
            texts.push(format!(
                "provider {}: {}",
                provider.provider_id, issue.message
            ));
        }
        for model in &provider.models {
            for issue in &model.issues {
                texts.push(format!(
                    "model {}/{}: {}",
                    provider.provider_id, model.model_id, issue.message
                ));
            }
        }
    }
    texts
}

impl ScreenConfig {
    /// Reads every source once. Never fails: what cannot be read becomes a notice and the
    /// original's fallback (defaults, the empty layer, the screen's own endpoint).
    pub fn load(inputs: &ScreenConfigInputs) -> ScreenConfig {
        Self::load_with(inputs, Some(&inputs.home))
    }

    /// [`ScreenConfig::load`] for a process without any home directory (no `HOME`, no passwd
    /// entry; R-T2-HOME-2): `inputs.home` is not used, no file under a home is read and no path
    /// under `/` is built for one. The original does not start at all then (pinned:
    /// [`NO_HOME_FAILURE`]); here the configuration loads without the user file (one diagnostic
    /// `config_file_invalid` with that text for `~/.polybius/cli/config.json`, also a notice),
    /// without the legacy import, and without the personal provider file unless
    /// `ZCODE_PERSONAL_PROVIDER_CONFIG_FILE` or a data base variable locates it (the original's
    /// provider step calls `homedir()` only when neither is set, line `H.providerEnv.*`). The
    /// project files, the `ZCODE_*` variables and the screen's layers load as always (the
    /// original's `createConfig` with an explicit user path loads them without a home, line
    /// `H.createConfig.userPath`). A `~/` path is the failure: [`ScreenConfig::try_storage_dir`],
    /// [`ScreenConfig::try_session_db_path`], and both saves when they would write under `~`.
    pub fn load_without_home(inputs: &ScreenConfigInputs) -> ScreenConfig {
        Self::load_with(inputs, None)
    }

    fn load_with(inputs: &ScreenConfigInputs, home: Option<&str>) -> ScreenConfig {
        let mut notices = Vec::new();
        let command_line = &inputs.command_line;
        let mode = command_line.mode.or(command_line.env_mode);
        let cli_overrides = mode.map(|mode| {
            json!({ "permission": { "mode": serde_json::to_value(mode).unwrap_or(Value::Null) } })
        });
        let (mut result, layers) = create_config_with_layers(&ConfigFactoryOptions {
            working_directory: Some(inputs.working_directory.clone()),
            env: inputs.env.clone(),
            cli_overrides,
            skip_user_config: home.is_none(),
            home: home.unwrap_or_default().to_string(),
            ..ConfigFactoryOptions::default()
        });
        if home.is_none() {
            let user = &mut result.sources.user;
            user.path = USER_FILE_UNEXPANDED.to_string();
            user.diagnostics.push(ConfigDiagnostic {
                code: ConfigDiagnosticCode::ConfigFileInvalid,
                file_path: Some(USER_FILE_UNEXPANDED.to_string()),
                message: NO_HOME_FAILURE.to_string(),
                path: None,
                severity: ConfigDiagnosticSeverity::Error,
            });
            result.sources.plugins.paths.user = USER_FILE_UNEXPANDED.to_string();
        }
        notices.extend(
            result
                .sources
                .user
                .diagnostics
                .iter()
                .map(diagnostic_notice),
        );
        notices.extend(
            result
                .sources
                .project
                .diagnostics
                .iter()
                .map(diagnostic_notice),
        );
        for (name, service) in OFFICIAL_SWITCHES {
            if trimmed_variable(&inputs.env, name).as_deref() == Some("1") {
                notices.push(format!(
                    "{name}=1: this build never downloads {service}; the switch has no effect"
                ));
            }
        }

        let base = data_base_dir(&inputs.env, home, &mut notices);
        let personal_file = trimmed_variable(&inputs.env, ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV)
            .or_else(|| {
                base.map(|base| {
                    format!(
                        "{base}/{root}/v2/{PERSONAL_PROVIDER_CONFIG_FILE_NAME}",
                        root = zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME
                    )
                })
            });
        let personal_file_known = personal_file.is_some();
        let personal_file = personal_file.unwrap_or_else(|| PERSONAL_FILE_UNEXPANDED.to_string());
        let builtin = load_builtin_release(inputs, &mut notices);
        let (personal, personal_origin, save_import) = if personal_file_known {
            load_personal_layer(&personal_file, home, &mut notices)
        } else {
            (empty_layer(), PersonalLayerOrigin::Empty, Ok(None))
        };
        let snapshot = match build_snapshot(builtin.as_ref(), &personal) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                notices.push(format!("provider configuration: {error}"));
                build_snapshot(None, &empty_layer()).expect("the empty layers resolve")
            }
        };
        let issues = if builtin.is_some() {
            personal_issue_texts(&snapshot)
        } else {
            Vec::new()
        };
        notices.extend(issues.iter().cloned());
        let snapshot = Arc::new(snapshot);
        let configured_default = personal.default_model_selection.clone();
        let initial = resolve_initial_model_selection(&ResolveInitialModelSelectionInput {
            configured_default: configured_default.as_ref(),
            registry: &snapshot.registry,
        });
        let facade = create_node_model_selection_facade(Arc::new(FixedRegistrySource {
            snapshot: snapshot.clone(),
        }));
        let model_side = ModelSide {
            snapshot,
            facade,
            configured_default,
            initial,
            personal_origin,
            personal_file,
            personal_file_known,
            builtin_loaded: builtin.is_some(),
            save_import,
        };

        let override_base_url = command_line
            .base_url
            .clone()
            .or_else(|| screen_variable(&inputs.env, "POLYBIUS_BASE_URL"));
        let override_model = command_line
            .model
            .clone()
            .or_else(|| screen_variable(&inputs.env, "POLYBIUS_MODEL"));
        let own_endpoint = ScreenEndpoint {
            provider_id: PROVIDER_ID.to_string(),
            model_id: override_model.clone(),
            base_url: override_base_url
                .clone()
                .unwrap_or_else(|| DEFAULT_BASE_URL.to_string()),
            api_key: screen_variable(&inputs.env, "POLYBIUS_API_KEY"),
            api_type: ProviderApiType::OpenaiChatCompletions,
            headers: Vec::new(),
            context_window: None,
            max_output_tokens: None,
            reasoning: None,
        };
        let model = if override_base_url.is_some() || override_model.is_some() {
            ScreenModel::Override(own_endpoint.clone())
        } else {
            Self::configured_model(&model_side, &personal, issues, own_endpoint.clone())
        };
        if let ScreenModel::Unusable { reasons } = &model {
            for reason in reasons {
                if !notices.contains(reason) {
                    notices.push(reason.clone());
                }
            }
        }

        ScreenConfig {
            home: home.unwrap_or_default().to_string(),
            home_known: home.is_some(),
            working_directory: inputs.working_directory.clone(),
            config: result.config,
            config_json: result.config_json,
            sources: result.sources,
            layers,
            command_line_source: if command_line.mode.is_some() {
                ConfigKeySource::CommandLine
            } else {
                ConfigKeySource::ScreenVariable
            },
            port: result.config_port,
            mode_given: mode.is_some(),
            notices,
            model_side,
            model,
            own_endpoint,
        }
    }

    fn configured_model(
        side: &ModelSide,
        personal: &ProviderConfigLayerUpdate,
        issues: Vec<String>,
        own_endpoint: ScreenEndpoint,
    ) -> ScreenModel {
        let (selection, source) = match &side.initial {
            InitialModelSelectionResolution::ConfiguredDefault { selection } => {
                (selection, "configured-default")
            }
            InitialModelSelectionResolution::RegistryFallback { selection } => {
                (selection, "registry-fallback")
            }
            InitialModelSelectionResolution::None => {
                if personal.providers.is_empty() && side.configured_default.is_none() {
                    return ScreenModel::Default(own_endpoint);
                }
                let mut reasons = issues;
                if !side.builtin_loaded {
                    reasons.push(BUILTIN_RELEASE_UNREADABLE.to_string());
                }
                if let Some(default) = &side.configured_default {
                    let input = ModelSelectionViewInput {
                        selection: Some(default.clone()),
                    };
                    let issue = side
                        .facade
                        .get_view(None, None, Some(&input))
                        .ok()
                        .and_then(|view| view.selection_issue)
                        .and_then(|issue| serde_json::to_value(issue).ok())
                        .and_then(|issue| issue.as_str().map(str::to_string))
                        .unwrap_or_else(|| "selection-missing".to_string());
                    reasons.push(format!(
                        "default model {}/{}: {issue}",
                        default.provider_id, default.model_id
                    ));
                }
                return ScreenModel::Unusable { reasons };
            }
        };
        let endpoint = side
            .snapshot
            .registry
            .providers
            .iter()
            .find(|provider| provider.provider_id == selection.provider_id)
            .and_then(|provider| registry_endpoint(provider, selection));
        match endpoint {
            Some(endpoint) => ScreenModel::Configured {
                selection: selection.clone(),
                source,
                endpoint,
            },
            None => ScreenModel::Unusable {
                reasons: vec![format!(
                    "model {}/{}: not in the registry",
                    selection.provider_id, selection.model_id
                )],
            },
        }
    }

    /// The merged configuration in the contract's types (every key of the original).
    pub fn config(&self) -> &RuntimeConfig {
        &self.config
    }

    /// The merged configuration as the original's JavaScript object.
    pub fn config_json(&self) -> &Value {
        &self.config_json
    }

    /// Where each part came from (user and project files, MCP server sources, plugins).
    pub fn sources(&self) -> &ConfigSources {
        &self.sources
    }

    /// The configuration port (get, set, subscribe), as the original's `configPort`.
    pub fn port(&self) -> &Arc<ConfigPortImpl> {
        &self.port
    }

    /// The home directory the configuration was read for (empty after
    /// [`ScreenConfig::load_without_home`]).
    pub fn home(&self) -> &str {
        &self.home
    }

    /// The home directory, `None` after [`ScreenConfig::load_without_home`].
    pub fn home_dir(&self) -> Option<&str> {
        self.home_known.then_some(self.home.as_str())
    }

    /// Every layer that set the key at `path` (nested object keys, e.g.
    /// `["modelStream", "idleTimeoutMs"]`), lowest priority first: the layers whose stated
    /// value reaches the effective value (`zc_adapters::config::config_factory::
    /// config_key_source_layers`, the flip test of `lanes/t4/config_sources_probe.ts`), or
    /// `[Default]` when no layer does (also when a later layer replaced the object that held
    /// the key: the original's object-replacement quirk), or nothing when the configuration
    /// has no value at the path. Several only for a merged list (`plugins.dirs`).
    pub fn key_sources(&self, path: &[&str]) -> Vec<ConfigKeySource> {
        let layers = config_key_source_layers(&self.layers, path);
        if layers.is_empty() {
            let present = path
                .iter()
                .try_fold(&self.config_json, |value, key| value.get(*key))
                .is_some();
            return if present {
                vec![ConfigKeySource::Default]
            } else {
                Vec::new()
            };
        }
        layers
            .into_iter()
            .map(|index| {
                let layer = &self.layers[index];
                let file = layer.path.clone().unwrap_or_default();
                match layer.scope {
                    ConfigScope::User => ConfigKeySource::UserFile(file),
                    ConfigScope::Project => ConfigKeySource::ProjectFile(file),
                    ConfigScope::Env => ConfigKeySource::Environment,
                    ConfigScope::Cli => self.command_line_source.clone(),
                    ConfigScope::System | ConfigScope::Session => ConfigKeySource::Default,
                }
            })
            .collect()
    }

    /// The layer whose value the key at `path` has (the highest of [`ScreenConfig::key_sources`]),
    /// `None` when the configuration has no value there.
    pub fn key_source(&self, path: &[&str]) -> Option<ConfigKeySource> {
        self.key_sources(path).pop()
    }

    /// R-T3-CFG-2: a file or a variable set `modelStream.idleTimeoutMs` (a valid value that no
    /// later layer replaced), so the stream idle limit is the user's even when it states the
    /// default 600000.
    pub fn model_stream_idle_timeout_set(&self) -> bool {
        !matches!(
            self.key_source(&["modelStream", "idleTimeoutMs"]),
            None | Some(ConfigKeySource::Default)
        )
    }

    /// R-T2-CFG-1: the project file whose `mcp` object supplies the project MCP servers: the
    /// last loaded project file with an own `mcp` object (a later one replaces the whole object,
    /// even an empty one; pinned: section M of `lanes/t4/config_sources_probe.ts`). `None`
    /// without such a file.
    pub fn project_mcp_file(&self) -> Option<&str> {
        self.layers
            .iter()
            .rev()
            .filter(|layer| layer.scope == ConfigScope::Project)
            .find(|layer| layer.config.get("mcp").is_some_and(Value::is_object))
            .and_then(|layer| layer.path.as_deref())
    }

    /// The working directory the project files were discovered from.
    pub fn working_directory(&self) -> &str {
        &self.working_directory
    }

    /// The start mode (`permission.mode` of the merged layers).
    pub fn permission_mode(&self) -> CollaborationMode {
        self.config.permission.mode
    }

    /// `POLYBIUS_MODE` or `--mode` named the mode; when false the screen consults the stored
    /// per-project mode first (the original: `--mode`, then the project's mode, then the files).
    pub fn mode_given(&self) -> bool {
        self.mode_given
    }

    /// The notices of the load, in order: configuration diagnostics (user file, then project
    /// files), environment notices, the provider configuration's notices.
    pub fn notices(&self) -> &[String] {
        &self.notices
    }

    /// `resolvePath(path)` with the screen's working directory as the process directory: `~/`
    /// is the home directory, a relative path is resolved against the working directory.
    fn resolve(&self, path: &str) -> String {
        if path.starts_with("~/") || path.starts_with('/') {
            resolve_path(path, &self.home)
        } else {
            resolve_path(&format!("{}/{path}", self.working_directory), &self.home)
        }
    }

    /// `resolvePath(config.storage.dir)` (R-PROF-1 d: the root of the agent profiles).
    pub fn storage_dir(&self) -> String {
        self.resolve(&self.config.storage.dir)
    }

    /// `resolvePath(config.storage.sessionDbPath)`.
    pub fn session_db_path(&self) -> String {
        self.resolve(&self.config.storage.session_db_path)
    }

    /// `resolvePath(path)`, or [`NO_HOME_FAILURE`] for a `~/` path without a home.
    fn try_resolve(&self, path: &str) -> Result<String, String> {
        if !self.home_known && path.starts_with("~/") {
            return Err(NO_HOME_FAILURE.to_string());
        }
        Ok(self.resolve(path))
    }

    /// [`ScreenConfig::storage_dir`], or [`NO_HOME_FAILURE`] when it starts with `~/` and the
    /// configuration was loaded without a home.
    pub fn try_storage_dir(&self) -> Result<String, String> {
        self.try_resolve(&self.config.storage.dir)
    }

    /// [`ScreenConfig::session_db_path`], or [`NO_HOME_FAILURE`] when it starts with `~/` and
    /// the configuration was loaded without a home.
    pub fn try_session_db_path(&self) -> Result<String, String> {
        self.try_resolve(&self.config.storage.session_db_path)
    }

    /// The model the screen starts with.
    pub fn model(&self) -> &ScreenModel {
        &self.model
    }

    /// The endpoint the screen starts with (`None` when the configuration cannot run).
    pub fn endpoint(&self) -> Option<&ScreenEndpoint> {
        match &self.model {
            ScreenModel::Override(endpoint) | ScreenModel::Default(endpoint) => Some(endpoint),
            ScreenModel::Configured { endpoint, .. } => Some(endpoint),
            ScreenModel::Unusable { .. } => None,
        }
    }

    /// R-PROF-1 c: the session's own selection as `provider/model` (the screen's own endpoint is
    /// the provider `polybius`; `None` when it names no model or the configuration cannot run).
    pub fn session_selection(&self) -> Option<ModelSelection> {
        match &self.model {
            ScreenModel::Configured { selection, .. } => Some(selection.clone()),
            ScreenModel::Override(endpoint) | ScreenModel::Default(endpoint) => {
                endpoint.model_id.as_ref().map(|model_id| ModelSelection {
                    provider_id: PROVIDER_ID.to_string(),
                    model_id: model_id.clone(),
                    options: None,
                })
            }
            ScreenModel::Unusable { .. } => None,
        }
    }

    fn own_endpoint_serves(&self, provider_id: &str) -> bool {
        provider_id == PROVIDER_ID
            && !self
                .model_side
                .snapshot
                .registry
                .providers
                .iter()
                .any(|provider| provider.provider_id == PROVIDER_ID)
    }

    /// R-PROF-1 a: the selection future execution will use, or its issue, as the original's
    /// protocol entry decides (`modelSelectionFacade.getView(undefined, undefined, {selection})`).
    /// The provider `polybius` is the screen's own endpoint and takes any model id.
    pub fn resolve_selection(&self, selection: ModelSelection) -> EffectiveModelSelectionResult {
        if self.own_endpoint_serves(&selection.provider_id) {
            return EffectiveModelSelectionResult {
                effective_selection: Some(selection),
                selection_issue: None,
            };
        }
        let input = ModelSelectionViewInput {
            selection: Some(selection),
        };
        match self.model_side.facade.get_view(None, None, Some(&input)) {
            Ok(view) => EffectiveModelSelectionResult {
                effective_selection: view.effective_selection.value_ref().cloned(),
                selection_issue: view.selection_issue,
            },
            Err(_) => EffectiveModelSelectionResult {
                effective_selection: None,
                selection_issue: Some(zc_shared::model_selection::SelectionIssue::ProviderNotFound),
            },
        }
    }

    /// R-PROF-1 b: the endpoint of a resolved selection (base URL, key, API format, request
    /// model id, window, output limit, reasoning rule). `None` when the registry has no such
    /// model.
    pub fn endpoint_for(&self, selection: &ModelSelection) -> Option<ScreenEndpoint> {
        if self.own_endpoint_serves(&selection.provider_id) {
            return Some(ScreenEndpoint {
                model_id: Some(selection.model_id.clone()),
                ..self.own_endpoint.clone()
            });
        }
        self.model_side
            .snapshot
            .registry
            .providers
            .iter()
            .find(|provider| provider.provider_id == selection.provider_id)
            .and_then(|provider| registry_endpoint(provider, selection))
    }

    /// The registry providers with their models, in the registry's order (`/model`'s list).
    pub fn registry_models(&self) -> Vec<(String, Vec<String>)> {
        self.model_side
            .snapshot
            .registry
            .providers
            .iter()
            .map(|provider| {
                (
                    provider.provider_id.clone(),
                    provider
                        .models
                        .iter()
                        .map(|model| model.model_id.clone())
                        .collect(),
                )
            })
            .collect()
    }

    /// (lane t18 run 5, R-T18-10) The registry providers the screen resolved, each under its
    /// declared id with its models (the runtime path registers them as they are). The type is
    /// `zc_provider::resolver::Provider` (`zc_provider::registry` uses it without re-export).
    pub fn registry_providers(&self) -> Vec<zc_provider::resolver::Provider> {
        self.model_side.snapshot.registry.providers.to_vec()
    }

    /// The configured default selection of the personal layer (`defaultModelSelection`).
    pub fn configured_default(&self) -> Option<&ModelSelection> {
        self.model_side.configured_default.as_ref()
    }

    /// Where the personal layer came from.
    pub fn personal_layer_origin(&self) -> PersonalLayerOrigin {
        self.model_side.personal_origin
    }

    /// The personal provider file (read when it exists; the file `/model` and `/effort` save).
    pub fn personal_provider_file(&self) -> &str {
        &self.model_side.personal_file
    }

    /// The text a turn fails with when the configuration cannot run.
    pub fn model_failure(&self) -> Option<&'static str> {
        matches!(self.model, ScreenModel::Unusable { .. }).then_some(MODEL_CREATION_FAILED_MESSAGE)
    }

    /// The original's memory switches that are false: `features.memory` (the original's
    /// `memory.enabled`) and `memory.use` (`bootstrap/src/app/runtime-config.ts`; its Project
    /// Memory needs both). Both default to true (pinned: `lanes/t4/config_probe.ts`, line
    /// `defaults`), and no variable or screen layer names them, so a false value here was written
    /// false by a configuration FILE (user or project) and not replaced by a later file (a later
    /// file naming `memory` without `use` restores the default: the replacement quirk, case
    /// `merge-memory`). A wrong type is a diagnostic and keeps the default.
    pub fn memory_switches_off(&self) -> Vec<&'static str> {
        let mut off = Vec::new();
        if !self.config.features.memory {
            off.push("features.memory");
        }
        if !self.config.memory.use_ {
            off.push("memory.use");
        }
        off
    }

    /// The screen's built-in memory is explicitly off: a configuration file set
    /// `features.memory` or `memory.use` to false. A default never turns it off.
    pub fn memory_explicitly_off(&self) -> bool {
        !self.memory_switches_off().is_empty()
    }

    /// The notice the screen shows when [`ScreenConfig::memory_explicitly_off`].
    pub fn memory_off_notice(&self) -> Option<String> {
        let off = self.memory_switches_off();
        match off.len() {
            0 => None,
            1 => Some(format!(
                "config: {} is false, so the built-in memory is off",
                off[0]
            )),
            _ => Some(format!(
                "config: {} are false, so the built-in memory is off",
                off.join(" and ")
            )),
        }
    }

    /// `/model` and `/effort`: saves `selection` (with its `options.reasoningLevel`; `None`
    /// clears it) as the personal file's `defaultModelSelection`, exactly as the original's
    /// `saveDefaultModelSelection` does (`cli/src/tui-prompt-handler.ts`): the personal
    /// repository's lock, its legacy import when the file is missing (here the in-memory layer
    /// of this load, see the module text), strict validation, canonical encoding, temporary file
    /// and rename, mode 0600. A broken or newer-version file is kept as it is and the save
    /// fails with its error. Returns the saved selection; the error is the original's
    /// `error.message` (show it with [`selection_save_warning`]). Never writes the data root
    /// marker. The loaded value itself does not change: the next start reads the saved file.
    pub fn save_default_selection(
        &self,
        selection: Option<&ModelSelection>,
    ) -> Result<Option<ModelSelection>, String> {
        if !self.model_side.personal_file_known {
            return Err(NO_HOME_FAILURE.to_string());
        }
        let import = self.model_side.save_import.clone();
        let import_legacy: ImportLegacy = Arc::new(move |_cancel: &CancelToken| match &import {
            Ok(update) => Ok(update.clone()),
            Err(message) => Err(ProviderNodeError::failed(message.clone())),
        });
        let personal = Arc::new(
            NodePersonalProviderConfigRepository::new(
                NodePersonalProviderConfigRepositoryOptions {
                    file_path: self.model_side.personal_file.clone(),
                    import_legacy: Some(import_legacy),
                    polling_interval_ms: Some(PollingIntervalMs::Disabled),
                    ..NodePersonalProviderConfigRepositoryOptions::default()
                },
            )
            .map_err(|error| error.to_string())?,
        );
        let repository =
            NodeModelSelectionConfigRepository::new(NodeModelSelectionConfigRepositoryOptions {
                personal_repository: personal.clone(),
            });
        let saved = repository.save_configured_default(selection, &CancelToken::new());
        repository.dispose();
        personal.dispose();
        saved.map_err(|error| {
            // The repository reads the file with serde_json, whose syntax error wording is not
            // the original engine's; a file that does not parse fails with the original's text
            // (`js_json_parse`, the wording of the rest of the port; pinned: `personal-broken`).
            if let Ok(bytes) = std::fs::read(&self.model_side.personal_file)
                && let Err(message) = js_json_parse(&String::from_utf8_lossy(&bytes))
            {
                return message;
            }
            match error {
                ProviderConfigError::Schema(error) => error.message(),
                ProviderConfigError::Failed(message) => message,
                ProviderConfigError::Cancelled(reason) => reason.to_string(),
            }
        })
    }

    /// The file `/locale` writes, the original's `getLocaleConfigPath(configResult)`
    /// (`bootstrap/src/app/locale-selection.ts`, called by the session's `setLocale`): the last
    /// project file that names `ui.locale` when the merged project files still hold
    /// `ui.locale`, else the user file. The merge's quirk decides: a deeper project file whose
    /// `ui` object lacks `locale` hides the earlier file's locale, and the user file is written
    /// (pinned: section L of `lanes/t4/config_sources_probe.ts`, case
    /// `deeper-ui-without-locale`); a project locale the schema refuses names no file. Without a
    /// home the user file is [`NO_HOME_FAILURE`].
    pub fn locale_config_path(&self) -> Result<String, String> {
        let project = &self.sources.project;
        if project.loaded
            && project.has_ui_locale
            && let Some(path) = &project.ui_locale_path
        {
            return Ok(path.clone());
        }
        if !self.home_known {
            return Err(NO_HOME_FAILURE.to_string());
        }
        Ok(self.sources.user.path.clone())
    }

    /// `/locale <tag>` (R-T3-CFG-3): writes `ui.locale` into [`ScreenConfig::locale_config_path`],
    /// as the original's session `setLocale` does (`updateUiLocaleInFileConfig(
    /// getLocaleConfigPath(configResult), locale)`): the file's other keys kept, 2-space JSON
    /// with a final newline, temporary file and rename; a missing file is created. Returns the
    /// written path; the error is the original's message. Never writes the data root marker.
    pub fn save_locale(&self, locale: UiLocale) -> Result<UiLocalePatchResult, String> {
        let source = self.locale_config_path()?;
        // Rulings R-ROOT-1 and R-ROOT-3: a project file under the original's name
        // (`zcode.json`, `.zcode/config.json`) is not changed; this program's file beside it is
        // created from its content and receives the change.
        let path = zc_shared::project_names::port_path(std::path::Path::new(&source))
            .display()
            .to_string();
        if path != source {
            zc_shared::project_names::seed_from_original(
                std::path::Path::new(&path),
                std::path::Path::new(&source),
            )
            .map_err(|error| error.to_string())?;
        }
        update_ui_locale_in_file_config(&path, locale, &self.home)
            .map_err(|error| error.to_string())
    }
}

/// The original's text when a switch succeeded but its save failed, appended to the command's
/// answer (`cli/src/command-center/model-selection.ts` `rememberCurrentModelSelection`).
pub fn selection_save_warning(message: &str) -> String {
    format!(
        "\nWarning: The current selection is active, but could not be saved as the default for new sessions: {message}"
    )
}

/// The original's error when the current selection has no model or no reasoning level
/// (`rememberCurrentModelSelection`); it is shown through [`selection_save_warning`].
pub const SELECTION_INCOMPLETE_MESSAGE: &str = "Current model selection is incomplete.";

#[cfg(test)]
mod tests {
    //! Scratch homes beside the test executable; no test reads the user's home directory. The
    //! expected values were printed by the original: `lanes/t4/model_side_probe.ts` (printout
    //! `lanes/t4/scratch/model-side-out/1796186031120.txt`, cases `reg ...`),
    //! `lanes/t4/model_save_probe.ts` (printout `lanes/t4/scratch/model-save-out/
    //! 1796188055417.txt`, the saves) and `lanes/t4/config_probe.ts` (the diagnostic and layer
    //! texts the adapters' tests pin). Every test runs on the bundled built-in release.
    use super::*;
    use std::path::{Path, PathBuf};
    use zc_shared::model_selection::{ModelSelectionOptions, SelectionIssue};

    const KEY: &str = "placeholder-not-a-key";

    /// The templates of the original's catalog that this build does not have.
    const REMOVED_TEMPLATES: [&str; 10] = [
        "zai-api",
        "zai-standard-api",
        "bigmodel-api",
        "bigmodel-standard-api",
        "moonshot-kimi",
        "minimax",
        "deepseek",
        "qwen-alibaba-model-studio-cn",
        "qwen-alibaba-model-studio-intl",
        "xiaomi-mimo",
    ];

    /// Whether `text` (an address or a pattern of one) names a host of those templates' vendors.
    /// The names are put together from parts, so that no line of this file names such a host.
    fn names_removed_vendor(text: &str) -> bool {
        let text = text.replace('\\', "");
        [
            ["z", ".ai"],
            ["bigmodel", ".cn"],
            ["moonshot", ".cn"],
            ["minimaxi", ".com"],
            ["deepseek", ".com"],
            ["aliyuncs", ".com"],
            ["xiaomimimo", ".com"],
        ]
        .iter()
        .map(|parts| parts.concat())
        .any(|host| text.contains(&format!("/{host}")) || text.contains(&format!(".{host}")))
    }

    fn strings_of<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
        match value {
            Value::String(text) => out.push(text),
            Value::Array(items) => items.iter().for_each(|item| strings_of(item, out)),
            Value::Object(map) => map.values().for_each(|item| strings_of(item, out)),
            _ => {}
        }
    }

    #[test]
    fn the_bundled_release_names_no_removed_vendor() {
        let release: Value = serde_json::from_str(BUNDLED_BUILTIN_RELEASE).expect("the release");
        let mut strings = Vec::new();
        strings_of(&release, &mut strings);
        for text in strings {
            assert!(!names_removed_vendor(text), "{text}");
            assert!(!REMOVED_TEMPLATES.contains(&text), "{text}");
        }
        let templates = release["config"]["providerConfigRules"]["templateRules"].as_array();
        assert_eq!(templates.expect("the templates").len(), 13);
        // The check itself: an address, a pattern of one, and a host that only looks alike.
        let host = ["z", ".ai"].concat();
        assert!(names_removed_vendor(&format!("https://api.{host}/v1")));
        assert!(names_removed_vendor(&format!(
            "https://{}/?",
            host.replace('.', "\\.")
        )));
        assert!(!names_removed_vendor(&format!("https://api.x{host}/v1")));
    }

    /// The bundled release is the original's shipped file without the entries of the removed
    /// templates: every line of it stands in the original in the same order, and the original
    /// without those entries is the same value. Compared with the reference tree beside the
    /// repository when it is there (a public clone has none: skipped with a note, except under
    /// `ZC_REF_REQUIRED`). Every other test runs on the bundled one.
    #[test]
    fn the_bundled_release_is_the_original_file_without_the_removed_templates() {
        assert_eq!(BUNDLED_BUILTIN_RELEASE.len(), 146_056);
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../ref/ZCodium-build/config/provider/zcode-builtin.json"
        );
        match std::fs::read_to_string(path) {
            Ok(text) => {
                assert_eq!(text.len(), 177_930);
                let mut original_lines = text.lines();
                for line in BUNDLED_BUILTIN_RELEASE.lines() {
                    assert!(
                        original_lines.any(|one| one == line),
                        "not in {path}: {line}"
                    );
                }
                let mut original: Value = serde_json::from_str(&text).expect("the original");
                for (rules, list) in [
                    ("providerConfigRules", "templateRules"),
                    ("modelConfigRules", "templateModelRules"),
                    ("modelConfigRules", "providerSiteRules"),
                ] {
                    let entries = original["config"][rules][list].as_array_mut();
                    entries.expect("a list").retain(|entry| {
                        let id = entry["templateId"].as_str().unwrap_or_default();
                        let site = entry["baseUrlMatch"].as_str().unwrap_or_default();
                        !REMOVED_TEMPLATES.contains(&id) && !names_removed_vendor(site)
                    });
                }
                let bundled: Value =
                    serde_json::from_str(BUNDLED_BUILTIN_RELEASE).expect("the release");
                assert!(
                    bundled == original,
                    "the bundled release differs from {path}"
                );
            }
            Err(error) => {
                assert!(
                    std::env::var_os("ZC_REF_REQUIRED").is_none(),
                    "ZC_REF_REQUIRED is set and the reference release is missing: {path}: {error}"
                );
                eprintln!("skipped: no reference tree ({path}: {error})");
            }
        }
    }

    #[test]
    fn an_unreadable_release_is_a_notice_and_no_configured_model() {
        let (home, workspace) = scratch("unreadable-release");
        write(&user_file(&home), &llama_user_file());
        let config = load(
            &home,
            &workspace,
            &[],
            ScreenCommandLine::default(),
            Some("{ \"revision\": 1, }".to_string()),
        );
        assert_eq!(
            config.notices(),
            [
                "built-in provider file the build's built-in provider definitions: SyntaxError: Expected double-quoted property name in JSON at position 17 (line 1 column 18)".to_string(),
                BUILTIN_RELEASE_UNREADABLE.to_string(),
                "default model local/m1: provider-not-found".to_string(),
            ]
        );
        assert_eq!(config.model_failure(), Some(MODEL_CREATION_FAILED_MESSAGE));
        let named = load(
            &home,
            &workspace,
            &[(
                ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV,
                "/nonexistent-release.json",
            )],
            ScreenCommandLine::default(),
            None,
        );
        assert!(
            named.notices()[0].starts_with("built-in provider file /nonexistent-release.json: "),
            "{:?}",
            named.notices()
        );
        assert_eq!(named.model_failure(), Some(MODEL_CREATION_FAILED_MESSAGE));
    }

    /// A fresh scratch root (home and a workspace with its own `.git`) beside the executable.
    fn scratch(name: &str) -> (String, String) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default();
        let root = std::env::current_exe()
            .expect("test executable")
            .parent()
            .expect("deps directory")
            .join("polybius-chat-config-scratch")
            .join(format!("{name}-{}-{stamp}", std::process::id()));
        let home = root.join("home");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&home).expect("scratch home");
        std::fs::create_dir_all(workspace.join(".git")).expect("scratch workspace");
        (home.display().to_string(), workspace.display().to_string())
    }

    fn write(path: &str, text: &str) {
        let path = Path::new(path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(path, text).expect("scratch file");
    }

    fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("readable").flatten() {
            let path = entry.path();
            if path.is_dir() {
                files_under(&path, out);
            }
            out.push(path);
        }
    }

    fn tree(home: &str) -> Vec<PathBuf> {
        let mut out = Vec::new();
        files_under(Path::new(home), &mut out);
        out.sort();
        out
    }

    fn user_file(home: &str) -> String {
        format!("{home}/.polybius/cli/config.json")
    }

    fn llama_user_file() -> String {
        format!(
            r#"{{"provider":{{"local":{{"kind":"openai-compatible","options":{{"baseURL":"http://127.0.0.1:8080/v1","apiKey":"{KEY}"}},"models":{{"m1":{{"limit":{{"context":32768,"output":4096}}}}}}}}}},"model":"local/m1"}}"#
        )
    }

    fn load(
        home: &str,
        workspace: &str,
        env: &[(&str, &str)],
        command_line: ScreenCommandLine,
        builtin: Option<String>,
    ) -> ScreenConfig {
        ScreenConfig::load(&ScreenConfigInputs {
            home: home.to_string(),
            working_directory: workspace.to_string(),
            env: env
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            command_line,
            builtin_release: builtin,
        })
    }

    fn selection(provider: &str, model: &str, level: Option<&str>) -> ModelSelection {
        ModelSelection {
            provider_id: provider.to_string(),
            model_id: model.to_string(),
            options: level.map(|level| ModelSelectionOptions {
                reasoning_level: Some(level.to_string()),
            }),
        }
    }

    #[test]
    fn the_llama_example_resolves_to_its_endpoint_and_nothing_is_written() {
        let (home, workspace) = scratch("llama");
        write(&user_file(&home), &llama_user_file());
        let before = tree(&home);
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        assert_eq!(
            tree(&home),
            before,
            "the load wrote under the home directory"
        );
        assert_eq!(config.notices(), [] as [String; 0]);
        assert_eq!(
            config.personal_layer_origin(),
            PersonalLayerOrigin::LegacyImport
        );
        assert_eq!(
            config.configured_default(),
            Some(&selection("local", "m1", None))
        );
        let ScreenModel::Configured {
            selection: chosen,
            source,
            endpoint,
        } = config.model()
        else {
            panic!("not configured: {:?}", config.model());
        };
        // `initial {"source":"registry-fallback","selection":{"providerId":"local",
        // "modelId":"m1","options":{"reasoningLevel":"enabled"}}}`
        assert_eq!(*source, "registry-fallback");
        assert_eq!(chosen, &selection("local", "m1", Some("enabled")));
        assert_eq!(endpoint.provider_id, "local");
        assert_eq!(endpoint.model_id.as_deref(), Some("m1"));
        assert_eq!(endpoint.base_url, "http://127.0.0.1:8080/v1");
        assert_eq!(endpoint.api_key.as_deref(), Some(KEY));
        assert_eq!(endpoint.api_type, ProviderApiType::OpenaiChatCompletions);
        assert!(endpoint.headers.is_empty());
        assert_eq!(endpoint.context_window, Some(32768));
        assert_eq!(endpoint.max_output_tokens, Some(4096));
        let reasoning = endpoint.reasoning.as_ref().expect("reasoning rule");
        assert_eq!(reasoning.levels, ["disabled", "enabled"]);
        assert_eq!(reasoning.level.as_deref(), Some("enabled"));
        assert_eq!(
            reasoning.level_map,
            "{\n  \"thinking\": {\n    \"type\": reasoningLevel == \"disabled\" || reasoningLevel == \"none\" ? \"disabled\" : \"enabled\"\n  },\n  \"enable_thinking\": reasoningLevel != \"disabled\" && reasoningLevel != \"none\",\n  \"reasoning_effort\": reasoningLevel == \"disabled\" ? \"none\" : reasoningLevel == \"enabled\" ? \"high\" : reasoningLevel,\n  \"reasoning\": {\n    \"effort\": reasoningLevel == \"disabled\" ? \"none\" : reasoningLevel == \"enabled\" ? \"high\" : reasoningLevel\n  }\n}"
        );
        assert_eq!(
            reasoning.max_output_tokens_map,
            "{'max_completion_tokens': maxOutputTokens}"
        );
        assert_eq!(config.session_selection(), Some(chosen.clone()));
        assert_eq!(config.model_failure(), None);
        assert!(
            !Path::new(config.personal_provider_file()).exists(),
            "the import wrote the personal file"
        );
        assert_eq!(
            config.personal_provider_file(),
            format!("{home}/.polybius/v2/provider_config.json")
        );
        assert!(
            !format!("{endpoint:?}").contains(KEY),
            "Debug shows the key"
        );
    }

    #[test]
    fn the_selection_resolver_answers_as_the_original_answered() {
        let (home, workspace) = scratch("resolver");
        write(&user_file(&home), &llama_user_file());
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        let local = |level: Option<&str>| selection("local", "m1", level);
        let cases: [(
            ModelSelection,
            Option<ModelSelection>,
            Option<SelectionIssue>,
        ); 8] = [
            (
                local(None),
                Some(local(None)),
                Some(SelectionIssue::ReasoningLevelMissing),
            ),
            (
                local(Some("high")),
                Some(local(None)),
                Some(SelectionIssue::ReasoningLevelNotSupported),
            ),
            (
                local(Some("low")),
                Some(local(None)),
                Some(SelectionIssue::ReasoningLevelNotSupported),
            ),
            (local(Some("disabled")), Some(local(Some("disabled"))), None),
            (
                local(Some("bogus")),
                Some(local(None)),
                Some(SelectionIssue::ReasoningLevelNotSupported),
            ),
            (
                selection("local", "nope", None),
                None,
                Some(SelectionIssue::ModelNotFound),
            ),
            (
                selection("nope", "m1", None),
                None,
                Some(SelectionIssue::ProviderNotFound),
            ),
            (
                selection("local", "m2", Some("high")),
                None,
                Some(SelectionIssue::ModelNotFound),
            ),
        ];
        for (input, effective, issue) in cases {
            let result = config.resolve_selection(input.clone());
            assert_eq!(result.effective_selection, effective, "{input:?}");
            assert_eq!(result.selection_issue, issue, "{input:?}");
        }
        // The screen's own endpoint is the provider `polybius` and takes any model id.
        let own = selection(PROVIDER_ID, "any-model", None);
        assert_eq!(
            config.resolve_selection(own.clone()).effective_selection,
            Some(own.clone())
        );
        let endpoint = config.endpoint_for(&own).expect("own endpoint");
        assert_eq!(endpoint.base_url, DEFAULT_BASE_URL);
        assert_eq!(endpoint.model_id.as_deref(), Some("any-model"));
        assert!(
            config
                .endpoint_for(&selection("local", "nope", None))
                .is_none()
        );
    }

    #[test]
    fn the_overrides_win_and_a_child_can_still_run_on_a_configured_provider() {
        let (home, workspace) = scratch("overrides");
        write(&user_file(&home), &llama_user_file());
        let by_option = load(
            &home,
            &workspace,
            &[("POLYBIUS_API_KEY", "placeholder-screen-key")],
            ScreenCommandLine {
                base_url: Some("http://127.0.0.1:9/v1".to_string()),
                ..ScreenCommandLine::default()
            },
            None,
        );
        let ScreenModel::Override(endpoint) = by_option.model() else {
            panic!("not the override: {:?}", by_option.model());
        };
        assert_eq!(endpoint.provider_id, PROVIDER_ID);
        assert_eq!(endpoint.base_url, "http://127.0.0.1:9/v1");
        assert_eq!(endpoint.model_id, None);
        assert_eq!(endpoint.api_key.as_deref(), Some("placeholder-screen-key"));
        assert_eq!(endpoint.reasoning, None);
        assert_eq!(by_option.session_selection(), None);
        let child = by_option
            .endpoint_for(&selection("local", "m1", Some("disabled")))
            .expect("the configured provider");
        assert_eq!(child.base_url, "http://127.0.0.1:8080/v1");
        assert_eq!(
            child.reasoning.expect("rule").level.as_deref(),
            Some("disabled")
        );

        let by_variable = load(
            &home,
            &workspace,
            &[("POLYBIUS_MODEL", "qwen"), ("POLYBIUS_BASE_URL", "  ")],
            ScreenCommandLine::default(),
            None,
        );
        let ScreenModel::Override(endpoint) = by_variable.model() else {
            panic!("not the override: {:?}", by_variable.model());
        };
        assert_eq!(endpoint.base_url, DEFAULT_BASE_URL);
        assert_eq!(endpoint.model_id.as_deref(), Some("qwen"));
        assert_eq!(
            by_variable.session_selection(),
            Some(selection(PROVIDER_ID, "qwen", None))
        );
    }

    #[test]
    fn a_provider_without_a_key_fails_with_the_original_texts() {
        let (home, workspace) = scratch("no-key");
        write(
            &user_file(&home),
            r#"{"provider":{"local":{"kind":"openai-compatible","options":{"baseURL":"http://127.0.0.1:8080/v1"},"models":{"m1":{}}}},"model":"local/m1"}"#,
        );
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        // `provider-issues local [{"code":"required-field-missing","path":["providers","local",
        // "access","apiKey"],"message":"<missing-field text> providers.local.access.apiKey"}]`
        // (the original's Chinese text, written escaped in `expected` below);
        // the default `local/m1` resolves to `provider-not-found`.
        let expected = [
            "provider local: \u{7f3a}\u{5c11}\u{5fc5}\u{586b}\u{914d}\u{7f6e} providers.local.access.apiKey".to_string(),
            "default model local/m1: provider-not-found".to_string(),
        ];
        assert_eq!(
            config.model(),
            &ScreenModel::Unusable {
                reasons: expected.to_vec()
            }
        );
        assert_eq!(config.notices(), expected);
        assert_eq!(config.endpoint(), None);
        assert_eq!(config.session_selection(), None);
        assert_eq!(config.model_failure(), Some("Model creation failed"));
    }

    #[test]
    fn a_broken_user_file_gives_its_diagnostic_and_the_defaults() {
        let (home, workspace) = scratch("broken-user");
        // config_probe `wrong-json-syntax`.
        write(
            &user_file(&home),
            "{ \"permission\": { \"mode\": \"plan\" }, }\n",
        );
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        let path = user_file(&home);
        assert_eq!(
            config.notices(),
            [
                // node's text (engine_errors_probe.out of lane t23, v26.15.0).
                format!(
                    "config {path}: Expected double-quoted property name in JSON at position 36 (line 1 column 37)"
                ),
                format!(
                    "legacy provider import {path}: SyntaxError: Expected double-quoted property name in JSON at position 36 (line 1 column 37)"
                ),
            ]
        );
        assert_eq!(config.permission_mode(), CollaborationMode::Build);
        assert!(!config.mode_given());
        let ScreenModel::Default(endpoint) = config.model() else {
            panic!("not the default: {:?}", config.model());
        };
        assert_eq!(endpoint.base_url, DEFAULT_BASE_URL);
    }

    #[test]
    fn the_personal_file_rules_and_the_legacy_keys_are_not_read() {
        let (home, workspace) = scratch("personal");
        write(&user_file(&home), &llama_user_file());
        // model_side_probe `personal-two`.
        let personal = format!(
            r#"{{"schemaVersion":1,"config":{{"providerConfigRules":{{"providerRules":[{{"providerId":"a","providerName":"Server A","config":{{"group":"standard-personal","access":{{"type":"api-key","apiKey":"{KEY}"}},"api":{{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:8081/v1"}},"personalModelIds":["x1","x2"],"modelOrder":["x2","x1"]}}}},{{"providerId":"b","config":{{"group":"standard-personal","access":{{"type":"api-key","apiKey":"{KEY}"}},"api":{{"type":"anthropic-messages","baseUrl":"http://127.0.0.1:8082"}},"personalModelIds":["y1"]}}}}]}},"modelConfigRules":{{"providerModelRules":[{{"providerId":"a","modelId":"x1","config":{{"properties":{{"contextWindow":65536}},"optionSpecs":{{"maxOutputTokens":{{"max":8192}}}}}}}}],"manualProviderModelRules":[]}},"defaultModelSelection":{{"providerId":"a","modelId":"x1","options":{{"reasoningLevel":"low"}}}}}}}}"#
        );
        write(
            &format!("{home}/.polybius/v2/provider_config.json"),
            &personal,
        );
        let before = tree(&home);
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        assert_eq!(
            tree(&home),
            before,
            "the load wrote under the home directory"
        );
        assert_eq!(config.notices(), [] as [String; 0]);
        assert_eq!(config.personal_layer_origin(), PersonalLayerOrigin::File);
        assert_eq!(
            config.registry_models(),
            [
                ("a".to_string(), vec!["x2".to_string(), "x1".to_string()]),
                ("b".to_string(), vec!["y1".to_string()]),
            ]
        );
        assert_eq!(
            config.configured_default(),
            Some(&selection("a", "x1", Some("low")))
        );
        let ScreenModel::Configured {
            selection: chosen,
            source,
            endpoint,
        } = config.model()
        else {
            panic!("not configured: {:?}", config.model());
        };
        assert_eq!(
            (*source, chosen),
            ("registry-fallback", &selection("a", "x2", Some("enabled")))
        );
        assert_eq!(endpoint.base_url, "http://127.0.0.1:8081/v1");
        assert_eq!(
            (endpoint.context_window, endpoint.max_output_tokens),
            (Some(200000), Some(32000))
        );
        let x1 = config
            .endpoint_for(&selection("a", "x1", None))
            .expect("a/x1");
        assert_eq!(
            (x1.context_window, x1.max_output_tokens),
            (Some(65536), Some(8192))
        );
        let y1 = config
            .endpoint_for(&selection("b", "y1", None))
            .expect("b/y1");
        assert_eq!(y1.api_type, ProviderApiType::AnthropicMessages);
        assert_eq!(y1.base_url, "http://127.0.0.1:8082");
        assert_eq!(y1.reasoning.expect("rule").levels, ["disabled", "enabled"]);
        assert_eq!(
            config
                .resolve_selection(selection("local", "m1", None))
                .selection_issue,
            Some(SelectionIssue::ProviderNotFound)
        );
    }

    #[test]
    fn a_broken_personal_file_is_a_notice_and_the_empty_layer() {
        for (name, text, error) in [
            (
                "broken-json",
                "{\"schemaVersion\": 1, ",
                "SyntaxError: Expected double-quoted property name in JSON at position 21 (line 1 column 22)".to_string(),
            ),
            (
                "bad-version",
                "{\"schemaVersion\":9,\"config\":{}}",
                "UnsupportedProviderConfigVersionError: Provider Config schemaVersion 9 \u{9ad8}\u{4e8e}\u{5f53}\u{524d}\u{652f}\u{6301}\u{7684} 1".to_string(),
            ),
        ] {
            let (home, workspace) = scratch(name);
            write(&user_file(&home), &llama_user_file());
            let file = format!("{home}/.polybius/v2/provider_config.json");
            write(&file, text);
            let before = tree(&home);
            let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
            assert_eq!(tree(&home), before, "{name}: the load wrote");
            assert_eq!(std::fs::read_to_string(&file).expect("kept"), text, "{name}");
            assert_eq!(config.notices(), [format!("personal provider file {file}: {error}")], "{name}");
            assert_eq!(config.personal_layer_origin(), PersonalLayerOrigin::Invalid);
            assert!(config.registry_models().is_empty(), "{name}");
            assert!(matches!(config.model(), ScreenModel::Default(_)), "{name}");
        }
    }

    /// The values one case of `lanes/t18/builtin_catalog_probe.out` has under `label`: the
    /// original's registry on this catalog.
    fn catalog_record(case: &str, label: &str) -> Vec<Value> {
        let head = format!("{case}\t{label}\t");
        include_str!("../../../lanes/t18/builtin_catalog_probe.out")
            .lines()
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).expect("a recorded value"))
            .collect()
    }

    /// The configuration of a recorded case, with what the original says of its providers and of
    /// the selections asked for already compared.
    fn load_catalog_case(case: &str) -> ScreenConfig {
        let (home, workspace) = scratch(case);
        let input = catalog_record(case, "input").remove(0);
        if let Some(text) = input["user"].as_str() {
            write(&user_file(&home), text);
        }
        if let Some(text) = input["personal"].as_str() {
            write(&format!("{home}/.polybius/v2/provider_config.json"), text);
        }
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        assert_eq!(
            vec![serde_json::json!(config.registry_models())],
            catalog_record(case, "providers"),
            "{case}"
        );
        assert_eq!(
            vec![serde_json::json!(config.configured_default())],
            catalog_record(case, "configured"),
            "{case}"
        );
        for row in catalog_record(case, "effective") {
            let ask = serde_json::from_value(row[0].clone()).expect("a selection");
            let found = config.resolve_selection(ask);
            assert_eq!(
                serde_json::json!([row[0], found.effective_selection, found.selection_issue]),
                row,
                "{case}"
            );
        }
        config
    }

    #[test]
    fn a_template_key_makes_the_template_a_provider_as_data() {
        let case = "template-stays";
        let config = load_catalog_case(case);
        let ScreenModel::Configured {
            selection: chosen,
            source,
            ..
        } = config.model()
        else {
            panic!("not configured: {:?}", config.model());
        };
        assert_eq!(
            vec![serde_json::json!({"source": source, "selection": chosen})],
            catalog_record(case, "initial")
        );
        let bodies = catalog_record(case, "body");
        assert_eq!(bodies.len(), 22);
        for row in bodies {
            let target = row[0].as_str().expect("provider/model");
            let (provider, model) = target.split_once('/').expect("provider/model");
            let endpoint = config
                .endpoint_for(&selection(provider, model, row[1].as_str()))
                .unwrap_or_else(|| panic!("no endpoint for {target}"));
            let fields = endpoint.option_fields().expect("the option maps");
            let fields = zc_json::stringify::to_string(&Value::Object(fields));
            assert_eq!(row[2], fields, "{row}");
        }
    }

    /// A key stored for a template the catalog no longer holds (by the legacy user file or in the
    /// personal file) gives no provider, no endpoint and no request.
    #[test]
    fn a_key_for_a_removed_template_reaches_no_address() {
        for case in ["legacy-of-a-removed-one", "personal-of-a-removed-one"] {
            let config = load_catalog_case(case);
            assert_eq!(
                catalog_record(case, "initial"),
                [serde_json::json!({"source": "none"})]
            );
            assert!(
                matches!(config.model(), ScreenModel::Unusable { .. }),
                "{case}: {:?}",
                config.model()
            );
            assert!(config.endpoint().is_none(), "{case}");
            assert_eq!(config.model_failure(), Some(MODEL_CREATION_FAILED_MESSAGE));
            for row in catalog_record(case, "effective") {
                let ask: ModelSelection =
                    serde_json::from_value(row[0].clone()).expect("a selection");
                assert!(config.endpoint_for(&ask).is_none(), "{case}: {row}");
            }
        }
    }

    #[test]
    fn the_mode_layers_follow_the_original_order_and_quirk() {
        let (home, workspace) = scratch("mode");
        write(
            &user_file(&home),
            r#"{"permission":{"mode":"plan","disallowedTools":["Bash"]}}"#,
        );
        let files = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        assert_eq!(files.permission_mode(), CollaborationMode::Plan);
        assert_eq!(files.config().permission.disallowed_tools, ["Bash"]);
        assert!(!files.mode_given());
        // A screen layer names `permission`: the whole object of the files is replaced
        // (config_probe `layers-cli-permission-replaces`).
        let variable = load(
            &home,
            &workspace,
            &[],
            ScreenCommandLine {
                env_mode: Some(CollaborationMode::Edit),
                ..ScreenCommandLine::default()
            },
            None,
        );
        assert_eq!(variable.permission_mode(), CollaborationMode::Edit);
        assert!(variable.config().permission.disallowed_tools.is_empty());
        assert!(variable.mode_given());
        let option = load(
            &home,
            &workspace,
            &[],
            ScreenCommandLine {
                env_mode: Some(CollaborationMode::Edit),
                mode: Some(CollaborationMode::Guarded),
                ..ScreenCommandLine::default()
            },
            None,
        );
        assert_eq!(option.permission_mode(), CollaborationMode::Guarded);
    }

    #[test]
    fn nothing_configured_keeps_the_default_url_and_storage_resolves_under_home() {
        let (home, workspace) = scratch("nothing");
        let config = load(
            &home,
            &workspace,
            &[("ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG", " 1 ")],
            ScreenCommandLine::default(),
            None,
        );
        assert_eq!(
            config.notices(),
            [
                "ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG=1: this build never downloads the official client configuration; the switch has no effect".to_string(),
            ]
        );
        let ScreenModel::Default(endpoint) = config.model() else {
            panic!("not the default: {:?}", config.model());
        };
        assert_eq!(endpoint.base_url, DEFAULT_BASE_URL);
        assert_eq!(endpoint.model_id, None);
        assert_eq!(config.storage_dir(), format!("{home}/.polybius"));
        assert_eq!(
            config.session_db_path(),
            format!("{home}/.polybius/cli/db/db.sqlite")
        );
        let moved = load(
            &home,
            &workspace,
            &[
                ("ZCODE_STORAGE_DIR", "/s/dir"),
                ("ZCODE_DATA_BASE_DIR", "/data"),
            ],
            ScreenCommandLine::default(),
            None,
        );
        assert_eq!(moved.storage_dir(), "/s/dir");
        assert_eq!(
            moved.personal_provider_file(),
            "/data/.polybius/v2/provider_config.json"
        );
        assert_eq!(moved.notices().len(), 1, "{:?}", moved.notices());
        assert!(
            moved.notices()[0].starts_with("[env] "),
            "{:?}",
            moved.notices()
        );
        let relative = load(
            &home,
            &workspace,
            &[("ZCODE_STORAGE_DIR", "rel/dir")],
            ScreenCommandLine::default(),
            None,
        );
        assert_eq!(relative.storage_dir(), format!("{workspace}/rel/dir"));
    }

    /// R-CFG-2: the request fields per level, as the original's option maps print them
    /// (`model_side_probe.ts` lines `reg <case> body <provider/model> <level>`).
    #[test]
    fn the_request_fields_of_each_level_are_the_original_bodies() {
        let cases = [
            ("llama-legacy", llama_user_file()),
            (
                "legacy-no-model-limits",
                r#"{"provider":{"local":{"kind":"openai-compatible","options":{"baseURL":"http://127.0.0.1:8080/v1","apiKey":"placeholder-not-a-key"},"models":{"m1":{}}}},"model":"local/m1"}"#.to_string(),
            ),
            (
                "legacy-anthropic",
                r#"{"provider":{"c":{"kind":"anthropic","options":{"apiKey":"placeholder-not-a-key","baseURL":"http://127.0.0.1:8083"},"models":{"claude-sonnet-4-5":{}}}},"model":"c/claude-sonnet-4-5"}"#.to_string(),
            ),
            (
                "legacy-openai",
                r#"{"provider":{"o":{"kind":"openai","options":{"apiKey":"placeholder-not-a-key","baseURL":"http://127.0.0.1:8084/v1"},"models":{"gpt-5":{}}}},"model":"o/gpt-5"}"#.to_string(),
            ),
            (
                "legacy-qwen-id",
                r#"{"provider":{"q":{"kind":"openai-compatible","options":{"apiKey":"placeholder-not-a-key","baseURL":"http://127.0.0.1:8085/v1"},"models":{"qwen3-coder-plus":{}}}},"model":"q/qwen3-coder-plus"}"#.to_string(),
            ),
        ];
        let bodies = [
            (
                "llama-legacy",
                "local/m1",
                "disabled",
                r#"{"thinking":{"type":"disabled"},"enable_thinking":false,"reasoning_effort":"none","reasoning":{"effort":"none"},"max_completion_tokens":4096}"#,
            ),
            (
                "llama-legacy",
                "local/m1",
                "enabled",
                r#"{"thinking":{"type":"enabled"},"enable_thinking":true,"reasoning_effort":"high","reasoning":{"effort":"high"},"max_completion_tokens":4096}"#,
            ),
            (
                "legacy-no-model-limits",
                "local/m1",
                "disabled",
                r#"{"thinking":{"type":"disabled"},"enable_thinking":false,"reasoning_effort":"none","reasoning":{"effort":"none"},"max_completion_tokens":32000}"#,
            ),
            (
                "legacy-no-model-limits",
                "local/m1",
                "enabled",
                r#"{"thinking":{"type":"enabled"},"enable_thinking":true,"reasoning_effort":"high","reasoning":{"effort":"high"},"max_completion_tokens":32000}"#,
            ),
            (
                "legacy-anthropic",
                "c/claude-sonnet-4-5",
                "disabled",
                r#"{"thinking":{"type":"disabled"},"max_tokens":32000}"#,
            ),
            (
                "legacy-anthropic",
                "c/claude-sonnet-4-5",
                "enabled",
                r#"{"thinking":{"type":"adaptive"},"output_config":{"effort":"high"},"max_tokens":32000}"#,
            ),
            (
                "legacy-openai",
                "o/gpt-5",
                "disabled",
                r#"{"reasoning":{"effort":"none"},"max_output_tokens":32000}"#,
            ),
            (
                "legacy-openai",
                "o/gpt-5",
                "enabled",
                r#"{"reasoning":{"effort":"high"},"max_output_tokens":32000}"#,
            ),
            (
                "legacy-qwen-id",
                "q/qwen3-coder-plus",
                "disabled",
                r#"{"thinking":{"type":"disabled"},"enable_thinking":false,"reasoning_effort":"none","reasoning":{"effort":"none"},"max_completion_tokens":32000}"#,
            ),
            (
                "legacy-qwen-id",
                "q/qwen3-coder-plus",
                "enabled",
                r#"{"thinking":{"type":"enabled"},"enable_thinking":true,"reasoning_effort":"high","reasoning":{"effort":"high"},"max_completion_tokens":32000}"#,
            ),
        ];
        let mut checked = 0;
        for (case, text) in &cases {
            let (home, workspace) = scratch(case);
            write(&user_file(&home), text);
            let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
            for (_, target, level, body) in bodies.iter().filter(|row| row.0 == *case) {
                let (provider, model) = target.split_once('/').expect("provider/model");
                let endpoint = config
                    .endpoint_for(&selection(provider, model, Some(level)))
                    .unwrap_or_else(|| panic!("{case}: no endpoint for {target}"));
                let fields = endpoint
                    .option_fields()
                    .unwrap_or_else(|error| panic!("{case} {target} {level}: {error}"));
                assert_eq!(
                    zc_json::stringify::to_string(&Value::Object(fields)),
                    *body,
                    "{case} {target} {level}"
                );
                checked += 1;
            }
        }
        assert_eq!(checked, bodies.len());
        let (home, workspace) = scratch("own-endpoint-fields");
        let own = load(
            &home,
            &workspace,
            &[],
            ScreenCommandLine {
                base_url: Some("http://127.0.0.1:9/v1".to_string()),
                ..ScreenCommandLine::default()
            },
            None,
        );
        let endpoint = own.endpoint().expect("the override");
        assert_eq!(endpoint.option_fields(), Ok(Map::new()));
    }

    /// The memory switches (`config_probe.ts`: `defaults` both true; `everykey-user`,
    /// `everykey-project` both false; `merge-memory` and `merge-features`: a later object
    /// without the key restores the default).
    #[test]
    fn the_memory_is_explicitly_off_only_when_a_file_says_false() {
        let (home, workspace) = scratch("memory-default");
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        assert!(!config.memory_explicitly_off());
        assert_eq!(config.memory_off_notice(), None);

        let (home, workspace) = scratch("memory-user");
        write(
            &user_file(&home),
            r#"{"features":{"memory":false},"memory":{"use":false}}"#,
        );
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        assert_eq!(
            config.memory_switches_off(),
            ["features.memory", "memory.use"]
        );
        assert!(config.memory_explicitly_off());
        assert_eq!(
            config.memory_off_notice().as_deref(),
            Some("config: features.memory and memory.use are false, so the built-in memory is off")
        );

        let (home, workspace) = scratch("memory-project");
        write(
            &format!("{workspace}/zcode.json"),
            r#"{"features":{"memory":false}}"#,
        );
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        assert_eq!(config.memory_switches_off(), ["features.memory"]);
        assert_eq!(
            config.memory_off_notice().as_deref(),
            Some("config: features.memory is false, so the built-in memory is off")
        );

        let (home, workspace) = scratch("memory-merge");
        write(&user_file(&home), r#"{"memory":{"use":false}}"#);
        write(&format!("{workspace}/zcode.json"), r#"{"memory":{}}"#);
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        assert!(!config.memory_explicitly_off());

        let (home, workspace) = scratch("memory-merge-features");
        write(
            &user_file(&home),
            r#"{"features":{"memory":false,"mcp":false}}"#,
        );
        write(
            &format!("{workspace}/zcode.json"),
            r#"{"features":{"rewind":false}}"#,
        );
        let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
        assert!(!config.memory_explicitly_off());
        assert!(!config.config().features.rewind);
    }

    /// `JSON.stringify(personalTwo)` of `model_save_probe.ts` (862 bytes, checked by the listing).
    const PERSONAL_TWO: &str = r#"{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"a","providerName":"Server A","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:8081/v1"},"personalModelIds":["x1","x2"],"modelOrder":["x2","x1"]}},{"providerId":"b","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"anthropic-messages","baseUrl":"http://127.0.0.1:8082"},"personalModelIds":["y1"]}}]},"modelConfigRules":{"providerModelRules":[{"providerId":"a","modelId":"x1","config":{"properties":{"contextWindow":65536},"optionSpecs":{"maxOutputTokens":{"max":8192}}}}],"manualProviderModelRules":[]},"defaultModelSelection":{"providerId":"a","modelId":"x1","options":{"reasoningLevel":"low"}}}}"#;

    /// Every entry under `dir` as the probe lists it: `path:kind:mode[:size]`, names sorted per
    /// directory, depth first, as one JSON array.
    fn listing(dir: &Path) -> String {
        use std::os::unix::fs::PermissionsExt;
        fn walk(root: &Path, dir: &Path, out: &mut Vec<Value>) {
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .expect("readable")
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            for name in names {
                let path = dir.join(&name);
                let meta = std::fs::symlink_metadata(&path).expect("metadata");
                let kind = if meta.is_dir() {
                    "d"
                } else if meta.file_type().is_symlink() {
                    "l"
                } else {
                    "f"
                };
                let relative = path.strip_prefix(root).expect("under the root").display();
                let mode = meta.permissions().mode() & 0o7777;
                out.push(Value::String(if kind == "f" {
                    format!("{relative}:{kind}:{mode:o}:{}", meta.len())
                } else {
                    format!("{relative}:{kind}:{mode:o}")
                }));
                if meta.is_dir() {
                    walk(root, &path, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        zc_json::stringify::to_string(&Value::Array(out))
    }

    fn text_value(bytes: Option<Vec<u8>>) -> String {
        match bytes {
            Some(bytes) => zc_json::stringify::to_string(&Value::String(
                String::from_utf8(bytes).expect("UTF-8"),
            )),
            None => "null".to_string(),
        }
    }

    /// The probe ran under umask 022 (its line `umask`): its `755` directories and `644` files
    /// are this process's default modes (measured beside the scratch home), its `600` is the
    /// writers' own mode. The error's name is dropped (`THROWS <name>: <message>`): the screen
    /// shows the message, as the original's warning does.
    fn expected_lines(prefix_filter: impl Fn(&str) -> bool, workspace: &str) -> Vec<String> {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = std::fs::metadata(workspace)
            .expect("workspace")
            .permissions()
            .mode()
            & 0o7777;
        let probe_file = format!("{workspace}/default-mode");
        write(&probe_file, "");
        let file_mode = std::fs::metadata(&probe_file)
            .expect("probe file")
            .permissions()
            .mode()
            & 0o7777;
        EXPECTED_SAVES
            .lines()
            .filter(|line| !line.is_empty() && prefix_filter(line))
            .map(|line| {
                let line = line
                    .replace(":d:755", &format!(":d:{dir_mode:o}"))
                    .replace(":f:644:", &format!(":f:{file_mode:o}:"));
                match line.split_once("\tresult\tTHROWS ") {
                    Some((head, rest)) => {
                        let message = rest.split_once(": ").map_or(rest, |(_, message)| message);
                        format!("{head}\tresult\tTHROWS {message}")
                    }
                    None => line,
                }
            })
            .collect()
    }

    /// Every differing line at once (each cut to 300 characters).
    fn assert_lines(actual: &[String], expected: &[String]) {
        let cut = |text: &str| text.chars().take(300).collect::<String>();
        let differences: Vec<String> = actual
            .iter()
            .zip(expected)
            .enumerate()
            .filter(|(_, (actual, expected))| actual != expected)
            .map(|(index, (actual, expected))| {
                format!(
                    "line {}:\n  got:  {}\n  want: {}",
                    index + 1,
                    cut(actual),
                    cut(expected)
                )
            })
            .collect();
        assert!(differences.is_empty(), "{}", differences.join("\n"));
        assert_eq!(actual.len(), expected.len());
    }

    /// One case of the save probe: name, user file, personal file, the saved selections.
    type SaveCase<'a> = (
        &'a str,
        Option<&'a str>,
        Option<&'a str>,
        Vec<Option<ModelSelection>>,
    );

    /// `/model` and `/effort` (R-CFG-4, R-CFG-3 option c): every case of
    /// `model_save_probe.ts` part 1 on the same inputs, every printout line reproduced (the
    /// returned selection or the message, whether the file changed, its exact text, the
    /// entries left under the home with their modes: no lock or temporary file, no marker).
    #[test]
    fn the_selection_save_writes_what_the_original_writes() {
        let llama = llama_user_file();
        let pretty = zc_json::stringify::to_string_pretty(
            &serde_json::from_str::<Value>(PERSONAL_TWO).expect("JSON"),
            4,
        );
        let future = PERSONAL_TWO.replacen("\"schemaVersion\":1", "\"schemaVersion\":9", 1);
        let empty_options = ModelSelection {
            provider_id: "local".to_string(),
            model_id: "m1".to_string(),
            options: Some(ModelSelectionOptions {
                reasoning_level: None,
            }),
        };
        let cases: Vec<SaveCase<'_>> = vec![
            (
                "legacy-first",
                Some(&llama),
                None,
                vec![
                    Some(selection("local", "m1", Some("disabled"))),
                    Some(selection("local", "m1", Some("enabled"))),
                    None,
                ],
            ),
            (
                "legacy-no-level",
                Some(&llama),
                None,
                vec![Some(selection("local", "m1", None))],
            ),
            (
                "personal-existing",
                Some(&llama),
                Some(PERSONAL_TWO),
                vec![Some(selection("b", "y1", Some("enabled")))],
            ),
            (
                "personal-pretty",
                None,
                Some(&pretty),
                vec![Some(selection("a", "x2", Some("disabled")))],
            ),
            (
                "personal-broken",
                Some(&llama),
                Some("{ \"schemaVersion\": 1, }"),
                vec![Some(selection("local", "m1", Some("enabled")))],
            ),
            (
                "personal-future",
                None,
                Some(&future),
                vec![Some(selection("a", "x1", Some("enabled")))],
            ),
            (
                "legacy-broken",
                Some("{ \"model\": \"local/m1\", }"),
                None,
                vec![Some(selection("local", "m1", Some("enabled")))],
            ),
            (
                "legacy-zod",
                Some(r#"{"model":"nomodel"}"#),
                None,
                vec![Some(selection("local", "m1", Some("enabled")))],
            ),
            (
                "legacy-unsupported",
                Some(
                    r#"{"provider":{"n":{"kind":"openai-compatible","options":{"apiKeyRequired":false}}}}"#,
                ),
                None,
                vec![Some(selection("n", "m", Some("enabled")))],
            ),
            (
                "legacy-template",
                Some(
                    r#"{"provider":{"builtin:zai":{"kind":"anthropic","options":{"apiKey":"placeholder-not-a-key"}}},"model":"builtin:zai/glm-4.6"}"#,
                ),
                None,
                vec![Some(selection("zai-api", "GLM-5.3", Some("max")))],
            ),
            (
                "nothing",
                None,
                None,
                vec![Some(selection("x", "y", Some("high")))],
            ),
            (
                "selection-invalid",
                Some(&llama),
                None,
                vec![
                    Some(selection("local", "", Some("enabled"))),
                    Some(empty_options),
                ],
            ),
        ];
        let mut lines = Vec::new();
        let mut last_workspace = String::new();
        for (name, legacy, personal, steps) in cases {
            let (home, workspace) = scratch(name);
            if let Some(text) = legacy {
                write(&user_file(&home), text);
            }
            if let Some(text) = personal {
                write(&format!("{home}/.polybius/v2/provider_config.json"), text);
            }
            lines.push(format!("{name}\tbefore\t{}", listing(Path::new(&home))));
            let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
            let file = config.personal_provider_file().to_string();
            for (index, step) in steps.iter().enumerate() {
                let step_no = index + 1;
                let before = std::fs::read(&file).ok();
                let result = match config.save_default_selection(step.as_ref()) {
                    Ok(Some(saved)) => zc_json::stringify::to_string(
                        &serde_json::to_value(saved).expect("selection"),
                    ),
                    Ok(None) => "null".to_string(),
                    Err(message) => format!("THROWS {}", message.replace('\n', "\\n")),
                };
                lines.push(format!("{name}\t{step_no}\tresult\t{result}"));
                let after = std::fs::read(&file).ok();
                lines.push(format!("{name}\t{step_no}\tchanged\t{}", before != after));
                lines.push(format!("{name}\t{step_no}\ttext\t{}", text_value(after)));
                lines.push(format!(
                    "{name}\t{step_no}\tlisting\t{}",
                    listing(Path::new(&home))
                ));
            }
            last_workspace = workspace;
        }
        let expected = expected_lines(|line| !line.starts_with("locale-"), &last_workspace);
        assert_lines(&lines, &expected);
    }

    /// `/locale` (`model_save_probe.ts` part 2): the user file patched as the original's
    /// `updateUiLocaleInFileConfig` patches it, a broken file kept and refused.
    #[test]
    fn the_locale_save_writes_what_the_original_writes() {
        let llama = llama_user_file();
        let cases = [
            ("locale-llama", Some(llama.as_str()), "zh-CN"),
            ("locale-nothing", None, "en-US"),
            (
                "locale-broken",
                Some("{ \"ui\": { \"theme\": \"dark\" }, }"),
                "zh-CN",
            ),
            (
                "locale-ui-kept",
                Some(r#"{"ui":{"theme":"light","locale":"en-US"},"model":"local/m1"}"#),
                "zh-CN",
            ),
        ];
        let mut lines = Vec::new();
        let mut last_workspace = String::new();
        for (name, text, tag) in cases {
            let (home, workspace) = scratch(name);
            let file = user_file(&home);
            if let Some(text) = text {
                write(&file, text);
            }
            lines.push(format!("{name}\tbefore\t{}", listing(Path::new(&home))));
            let config = load(&home, &workspace, &[], ScreenCommandLine::default(), None);
            let locale: UiLocale = serde_json::from_value(json!(tag)).expect("locale");
            let result = match config.save_locale(locale) {
                Ok(patched) => zc_json::stringify::to_string(&json!({
                    "locale": patched.locale,
                    "path": if patched.path == file { "<FILE>".to_string() } else { patched.path },
                })),
                Err(message) => {
                    format!(
                        "THROWS {}",
                        message.replace(&home, &format!("<ROOT>/{name}"))
                    )
                }
            };
            lines.push(format!("{name}\t1\tresult\t{result}"));
            lines.push(format!(
                "{name}\t1\ttext\t{}",
                text_value(std::fs::read(&file).ok())
            ));
            lines.push(format!("{name}\t1\tlisting\t{}", listing(Path::new(&home))));
            last_workspace = workspace;
        }
        let expected = expected_lines(|line| line.starts_with("locale-"), &last_workspace);
        assert_lines(&lines, &expected);
    }

    /// `lanes/t4/scratch/model-save-out/1796188393333.txt` (89 lines) without its `umask` line,
    /// emitted by a generator: ASCII lines raw, the one line with the original's Chinese text
    /// escaped.
    /// A case directory of `lanes/t4/config_sources_probe.ts` under a fresh scratch root:
    /// `repo/.git`, the user file under `home/` (when given) and the project files (compact
    /// JSON text in the probe's key order). Returns (case directory, home, working directory).
    fn probe_case(
        root: &str,
        user: Option<&str>,
        files: &[(&str, &str)],
        cwd: &str,
    ) -> (String, String, String) {
        let home = format!("{root}/home");
        std::fs::create_dir_all(format!("{root}/repo/.git")).expect("case .git");
        std::fs::create_dir_all(&home).expect("case home");
        if let Some(user) = user {
            write(&user_file(&home), user);
        }
        for (relative, text) in files {
            write(&format!("{root}/{relative}"), text);
        }
        let working_directory = format!("{root}/{cwd}");
        std::fs::create_dir_all(&working_directory).expect("case working directory");
        (root.to_string(), home, working_directory)
    }

    /// A case of sections L and M: name, user file text, project files, working directory.
    type ProbeCase<'a> = (&'a str, Option<&'a str>, Vec<(&'a str, &'a str)>, &'a str);

    fn scratch_root(name: &str) -> String {
        let (home, _) = scratch(name);
        Path::new(&home)
            .parent()
            .expect("scratch root")
            .display()
            .to_string()
    }

    #[test]
    fn the_source_of_a_key_is_the_layer_the_original_names() {
        // Probe lines `K.none`, `K.user-600000`, `K.user-600000-project-empty`,
        // `K.user-project`, `K.user-invalid`, `K.ui-object-replaced`, `K.env-storage`
        // (`lanes/t4/scratch/sources-out/1796210154291.txt`); the whole K section is replayed on
        // the adapters by `config_factory::tests::the_source_of_a_key_is_the_layer_the_
        // originals_flip_test_names`.
        let root = scratch_root("key-source");
        const IDLE: [&str; 2] = ["modelStream", "idleTimeoutMs"];
        let case =
            |name: &str, user: Option<&str>, files: &[(&str, &str)], env: &[(&str, &str)]| {
                let (dir, home, cwd) = probe_case(&format!("{root}/{name}"), user, files, "repo");
                (
                    dir,
                    load(&home, &cwd, env, ScreenCommandLine::default(), None),
                )
            };

        let (_, none) = case("none", None, &[], &[]);
        assert_eq!(none.config().model_stream.idle_timeout_ms, 600000);
        assert_eq!(none.key_source(&IDLE), Some(ConfigKeySource::Default));
        assert!(!none.model_stream_idle_timeout_set());
        assert_eq!(
            none.key_source(&["ui", "locale"]),
            Some(ConfigKeySource::Default)
        );
        assert_eq!(none.key_source(&["no", "such", "key"]), None);
        assert!(none.key_sources(&["no", "such", "key"]).is_empty());

        let stated = r#"{"modelStream":{"idleTimeoutMs":600000}}"#;
        let (dir, user) = case("user-600000", Some(stated), &[], &[]);
        assert_eq!(user.config().model_stream.idle_timeout_ms, 600000);
        assert_eq!(
            user.key_source(&IDLE),
            Some(ConfigKeySource::UserFile(user_file(&format!("{dir}/home"))))
        );
        assert!(user.model_stream_idle_timeout_set());

        let empty = [("repo/zcode.json", r#"{"modelStream":{}}"#)];
        let (_, replaced) = case("user-600000-project-empty", Some(stated), &empty, &[]);
        assert_eq!(replaced.config().model_stream.idle_timeout_ms, 600000);
        assert_eq!(replaced.key_source(&IDLE), Some(ConfigKeySource::Default));
        assert!(!replaced.model_stream_idle_timeout_set());

        let both = [(
            "repo/zcode.json",
            r#"{"modelStream":{"idleTimeoutMs":7000}}"#,
        )];
        let user_5000 = r#"{"modelStream":{"idleTimeoutMs":5000}}"#;
        let (dir, project) = case("user-project", Some(user_5000), &both, &[]);
        assert_eq!(project.config().model_stream.idle_timeout_ms, 7000);
        assert_eq!(
            project.key_sources(&IDLE),
            vec![ConfigKeySource::ProjectFile(format!(
                "{dir}/repo/zcode.json"
            ))]
        );
        assert!(project.model_stream_idle_timeout_set());

        let invalid = r#"{"modelStream":{"idleTimeoutMs":-1}}"#;
        let (_, refused) = case("user-invalid", Some(invalid), &[], &[]);
        assert_eq!(refused.config().model_stream.idle_timeout_ms, 600000);
        assert_eq!(refused.key_source(&IDLE), Some(ConfigKeySource::Default));
        assert!(!refused.model_stream_idle_timeout_set());
        assert_eq!(refused.notices().len(), 1, "{:?}", refused.notices());

        let theme = [("repo/zcode.json", r#"{"ui":{"theme":"light"}}"#)];
        let user_locale = r#"{"ui":{"locale":"zh-CN"}}"#;
        let (dir, ui) = case("ui-object-replaced", Some(user_locale), &theme, &[]);
        assert_eq!(ui.config_json()["ui"]["locale"], "en-US");
        assert_eq!(
            ui.key_source(&["ui", "locale"]),
            Some(ConfigKeySource::Default)
        );
        assert_eq!(
            ui.key_source(&["ui", "theme"]),
            Some(ConfigKeySource::ProjectFile(format!(
                "{dir}/repo/zcode.json"
            )))
        );

        let storage = r#"{"storage":{"dir":"~/a","sessionDbPath":"~/s.db"}}"#;
        let (_, env) = case(
            "env-storage",
            Some(storage),
            &[],
            &[("ZCODE_STORAGE_DIR", "/x")],
        );
        assert_eq!(
            env.key_source(&["storage", "dir"]),
            Some(ConfigKeySource::Environment)
        );
        assert_eq!(
            env.key_source(&["storage", "sessionDbPath"]),
            Some(ConfigKeySource::Default)
        );

        // The screen's two command line layers travel as the one patch (module text); which of
        // them set `permission.mode` is told apart (no counterpart in the original).
        let (_, _, cwd) = probe_case(&format!("{root}/modes"), None, &[], "repo");
        let home = format!("{root}/modes/home");
        let variable = load(
            &home,
            &cwd,
            &[],
            ScreenCommandLine {
                env_mode: Some(CollaborationMode::Plan),
                ..ScreenCommandLine::default()
            },
            None,
        );
        assert_eq!(
            variable.key_source(&["permission", "mode"]),
            Some(ConfigKeySource::ScreenVariable)
        );
        let option = load(
            &home,
            &cwd,
            &[],
            ScreenCommandLine {
                env_mode: Some(CollaborationMode::Plan),
                mode: Some(CollaborationMode::Build),
                ..ScreenCommandLine::default()
            },
            None,
        );
        assert_eq!(
            option.key_source(&["permission", "mode"]),
            Some(ConfigKeySource::CommandLine)
        );
    }

    #[test]
    fn the_locale_save_writes_the_file_the_original_writes() {
        // Section L of `lanes/t4/scratch/sources-out/1796210154291.txt`, line for line.
        let root = scratch_root("locale-file");
        let locale = r#"{"ui":{"locale":"en-US"}}"#;
        let cases: [ProbeCase; 8] = [
            (
                "no-project",
                Some(r#"{"ui":{"locale":"en-US"},"logging":{"level":"debug"}}"#),
                vec![],
                "repo",
            ),
            (
                "project-declares",
                Some(locale),
                vec![(
                    "repo/zcode.json",
                    r#"{"ui":{"locale":"en-US","theme":"dark"},"features":{"mcp":false}}"#,
                )],
                "repo",
            ),
            (
                "project-declares-no-user-file",
                None,
                vec![("repo/.zcode/config.json", locale)],
                "repo",
            ),
            (
                "deeper-ui-without-locale",
                Some(locale),
                vec![
                    ("repo/zcode.json", locale),
                    ("repo/sub/zcode.json", r#"{"ui":{"theme":"dark"}}"#),
                ],
                "repo/sub",
            ),
            (
                "deeper-file-without-ui",
                None,
                vec![
                    ("repo/zcode.json", locale),
                    ("repo/sub/zcode.json", r#"{"features":{"mcp":false}}"#),
                ],
                "repo/sub",
            ),
            (
                "two-files-one-directory",
                None,
                vec![
                    ("repo/zcode.json", locale),
                    ("repo/.zcode/config.json", locale),
                ],
                "repo",
            ),
            (
                "project-invalid-locale",
                Some(locale),
                vec![("repo/zcode.json", r#"{"ui":{"locale":"fr-FR"}}"#)],
                "repo",
            ),
            (
                "project-theme-only",
                None,
                vec![("repo/zcode.json", r#"{"ui":{"theme":"dark"}}"#)],
                "repo",
            ),
        ];
        let text = |value: &Value| zc_json::stringify::to_string(value);
        let mut lines = Vec::new();
        for (name, user, files, cwd) in &cases {
            let (dir, home, working_directory) =
                probe_case(&format!("{root}/L/{name}"), *user, files, cwd);
            let config = load(
                &home,
                &working_directory,
                &[],
                ScreenCommandLine::default(),
                None,
            );
            let relative = |path: &str| {
                path.strip_prefix(&format!("{dir}/"))
                    .unwrap_or(path)
                    .to_string()
            };
            let project = &config.sources().project;
            let path = config.locale_config_path().expect("a home is known");
            let saved = config
                .save_locale(UiLocale::ZhCn)
                .expect("the save succeeds");
            let source_before = std::fs::read(&path).ok();
            // Rulings R-ROOT-1 / R-ROOT-3: the save lands in `saved.path` (this program's name
            // beside a file of the original's name, which keeps its bytes).
            let written = std::fs::read_to_string(&saved.path).expect("the written file");
            if saved.path != path {
                assert_eq!(std::fs::read(&path).ok(), source_before, "{name}");
            }
            lines.push(format!(
                "L.{name}\t{{\"hasUiLocale\":{},\"uiLocalePath\":{},\"path\":{},\"persisted\":{},\"locale\":{},\"text\":{},\"userExists\":{}}}",
                project.has_ui_locale,
                project
                    .ui_locale_path
                    .as_deref()
                    .map_or("null".to_string(), |path| text(&json!(relative(path)))),
                text(&json!(relative(&path))),
                text(&json!(relative(&saved.path))),
                text(&serde_json::to_value(saved.locale).expect("locale")),
                text(&json!(written)),
                Path::new(&user_file(&home)).exists(),
            ));
        }
        // The original's rows with the persisted file mapped to this program's name (rulings
        // R-ROOT-1 / R-ROOT-3); every other field is the original's.
        let port_persisted = |row: &str| -> String {
            let key = "\"persisted\":\"";
            let Some(start) = row.find(key).map(|at| at + key.len()) else {
                return row.to_string();
            };
            let end = start + row[start..].find('"').expect("a closed string");
            let ported = zc_shared::project_names::port_path(Path::new(&row[start..end]));
            format!("{}{}{}", &row[..start], ported.display(), &row[end..])
        };
        let expected: Vec<String> = EXPECTED_LOCALE_FILES.lines().map(port_persisted).collect();
        for (index, (actual, expected)) in lines.iter().zip(&expected).enumerate() {
            assert_eq!(actual, expected, "line {}", index + 1);
        }
        assert_eq!(lines.len(), expected.len(), "line count");
    }

    const EXPECTED_LOCALE_FILES: &str = r##"L.no-project	{"hasUiLocale":false,"uiLocalePath":null,"path":"home/.polybius/cli/config.json","persisted":"home/.polybius/cli/config.json","locale":"zh-CN","text":"{\n  \"ui\": {\n    \"locale\": \"zh-CN\"\n  },\n  \"logging\": {\n    \"level\": \"debug\"\n  }\n}\n","userExists":true}
L.project-declares	{"hasUiLocale":true,"uiLocalePath":"repo/zcode.json","path":"repo/zcode.json","persisted":"repo/zcode.json","locale":"zh-CN","text":"{\n  \"ui\": {\n    \"locale\": \"zh-CN\",\n    \"theme\": \"dark\"\n  },\n  \"features\": {\n    \"mcp\": false\n  }\n}\n","userExists":true}
L.project-declares-no-user-file	{"hasUiLocale":true,"uiLocalePath":"repo/.zcode/config.json","path":"repo/.zcode/config.json","persisted":"repo/.zcode/config.json","locale":"zh-CN","text":"{\n  \"ui\": {\n    \"locale\": \"zh-CN\"\n  }\n}\n","userExists":false}
L.deeper-ui-without-locale	{"hasUiLocale":false,"uiLocalePath":"repo/zcode.json","path":"home/.polybius/cli/config.json","persisted":"home/.polybius/cli/config.json","locale":"zh-CN","text":"{\n  \"ui\": {\n    \"locale\": \"zh-CN\"\n  }\n}\n","userExists":true}
L.deeper-file-without-ui	{"hasUiLocale":true,"uiLocalePath":"repo/zcode.json","path":"repo/zcode.json","persisted":"repo/zcode.json","locale":"zh-CN","text":"{\n  \"ui\": {\n    \"locale\": \"zh-CN\"\n  }\n}\n","userExists":false}
L.two-files-one-directory	{"hasUiLocale":true,"uiLocalePath":"repo/.zcode/config.json","path":"repo/.zcode/config.json","persisted":"repo/.zcode/config.json","locale":"zh-CN","text":"{\n  \"ui\": {\n    \"locale\": \"zh-CN\"\n  }\n}\n","userExists":false}
L.project-invalid-locale	{"hasUiLocale":false,"uiLocalePath":null,"path":"home/.polybius/cli/config.json","persisted":"home/.polybius/cli/config.json","locale":"zh-CN","text":"{\n  \"ui\": {\n    \"locale\": \"zh-CN\"\n  }\n}\n","userExists":true}
L.project-theme-only	{"hasUiLocale":false,"uiLocalePath":null,"path":"home/.polybius/cli/config.json","persisted":"home/.polybius/cli/config.json","locale":"zh-CN","text":"{\n  \"ui\": {\n    \"locale\": \"zh-CN\"\n  }\n}\n","userExists":true}
"##;

    #[test]
    fn the_project_mcp_file_is_the_one_whose_object_the_original_merges() {
        // Section M of `lanes/t4/scratch/sources-out/1796210154291.txt`, line for line: the
        // probe's `supplying` is the file whose added server reaches the effective servers.
        let root = scratch_root("mcp-file");
        let p = r#"{"mcp":{"servers":{"p":{"command":"a"}}}}"#;
        let q = r#"{"mcp":{"servers":{"q":{"command":"b"}}}}"#;
        let cases: [ProbeCase; 5] = [
            (
                "deeper-ui",
                None,
                vec![
                    ("repo/zcode.json", p),
                    ("repo/sub/zcode.json", r#"{"ui":{"theme":"dark"}}"#),
                ],
                "repo/sub",
            ),
            (
                "deeper-servers",
                None,
                vec![("repo/zcode.json", p), ("repo/sub/zcode.json", q)],
                "repo/sub",
            ),
            (
                "deeper-empty-mcp",
                None,
                vec![
                    ("repo/zcode.json", p),
                    ("repo/sub/zcode.json", r#"{"mcp":{}}"#),
                ],
                "repo/sub",
            ),
            (
                "one-directory",
                None,
                vec![("repo/zcode.json", p), ("repo/.zcode/config.json", q)],
                "repo",
            ),
            (
                "user-only",
                Some(r#"{"mcp":{"servers":{"u":{"command":"u"}}}}"#),
                vec![],
                "repo",
            ),
        ];
        let text = |value: &Value| zc_json::stringify::to_string(value);
        let mut lines = Vec::new();
        for (name, user, files, cwd) in &cases {
            let (dir, home, working_directory) =
                probe_case(&format!("{root}/M/{name}"), *user, files, cwd);
            let config = load(
                &home,
                &working_directory,
                &[],
                ScreenCommandLine::default(),
                None,
            );
            let relative = |path: &str| {
                path.strip_prefix(&format!("{dir}/"))
                    .unwrap_or(path)
                    .to_string()
            };
            let servers: Vec<String> = config.config_json()["mcp"]["servers"]
                .as_object()
                .map(|servers| servers.keys().cloned().collect())
                .unwrap_or_default();
            let sources =
                serde_json::to_value(&config.sources().mcp.server_sources).expect("sources");
            let project_path = config
                .sources()
                .project
                .path
                .as_deref()
                .map_or("null".to_string(), |path| text(&json!(relative(path))));
            let supplying: Vec<String> = config
                .project_mcp_file()
                .map(relative)
                .into_iter()
                .collect();
            lines.push(format!(
                "M.{name}\t{{\"servers\":{},\"serverSources\":{},\"projectPath\":{project_path},\"supplying\":{}}}",
                text(&json!(servers)),
                text(&sources),
                text(&json!(supplying)),
            ));
        }
        let expected: Vec<&str> = EXPECTED_MCP_FILES.lines().collect();
        for (index, (actual, expected)) in lines.iter().zip(&expected).enumerate() {
            assert_eq!(actual, expected, "line {}", index + 1);
        }
        assert_eq!(lines.len(), expected.len(), "line count");
    }

    const EXPECTED_MCP_FILES: &str = r##"M.deeper-ui	{"servers":["p"],"serverSources":{"p":"project"},"projectPath":"repo/sub/zcode.json","supplying":["repo/zcode.json"]}
M.deeper-servers	{"servers":["q"],"serverSources":{"q":"project"},"projectPath":"repo/sub/zcode.json","supplying":["repo/sub/zcode.json"]}
M.deeper-empty-mcp	{"servers":[],"serverSources":{},"projectPath":"repo/sub/zcode.json","supplying":["repo/sub/zcode.json"]}
M.one-directory	{"servers":["q"],"serverSources":{"q":"project"},"projectPath":"repo/.zcode/config.json","supplying":["repo/.zcode/config.json"]}
M.user-only	{"servers":["u"],"serverSources":{"u":"user"},"projectPath":null,"supplying":[]}
"##;

    #[test]
    fn a_load_without_home_reads_nothing_under_a_home() {
        // Pinned in no-home mode (`lanes/t4/scratch/nohome-out/1796210167498.txt`): node's
        // `os.homedir()` text (`H.homedir.node`); `createConfig` with an explicit user path
        // loads the project file (`H.createConfig.userPath`: project `repo/zcode.json`, locale
        // en-US, servers [p], storage dir `~/.polybius`, user file not loaded); the provider step
        // calls `homedir()` only without a data base variable (`H.providerEnv.*`); a user-file
        // locale save fails with the homedir error (`H.localeSave.user`).
        let root = scratch_root("no-home");
        let would_be_home = format!("{root}/would-be-home");
        write(
            &user_file(&would_be_home),
            r#"{"mcp":{"servers":{"u":{"command":"u"}}},"ui":{"theme":"dark"}}"#,
        );
        write(
            &format!("{would_be_home}/.polybius/v2/provider_config.json"),
            PERSONAL_TWO,
        );
        let before = tree(&would_be_home);
        let project = r#"{"ui":{"locale":"en-US"},"mcp":{"servers":{"p":{"command":"a"}}}}"#;
        let (dir, _, cwd) = probe_case(&root, None, &[("repo/zcode.json", project)], "repo");
        let inputs = |env: &[(&str, &str)]| ScreenConfigInputs {
            home: would_be_home.clone(),
            working_directory: cwd.clone(),
            env: env
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            ..ScreenConfigInputs::default()
        };

        let config = ScreenConfig::load_without_home(&inputs(&[]));
        assert_eq!(config.home(), "");
        assert_eq!(config.home_dir(), None);
        let user = &config.sources().user;
        assert!(!user.loaded);
        assert_eq!(user.path, USER_FILE_UNEXPANDED);
        assert_eq!(user.diagnostics.len(), 1);
        assert_eq!(user.diagnostics[0].message, NO_HOME_FAILURE);
        assert_eq!(
            user.diagnostics[0].file_path.as_deref(),
            Some(USER_FILE_UNEXPANDED)
        );
        assert_eq!(
            config.notices(),
            [format!("config {USER_FILE_UNEXPANDED}: {NO_HOME_FAILURE}")]
        );
        assert_eq!(config.sources().plugins.paths.user, USER_FILE_UNEXPANDED);
        assert_eq!(
            config.sources().project.path.as_deref(),
            Some(format!("{dir}/repo/zcode.json").as_str())
        );
        assert_eq!(config.config_json()["ui"]["locale"], "en-US");
        assert_eq!(config.config_json()["ui"]["theme"], "auto");
        let servers: Vec<&String> = config.config_json()["mcp"]["servers"]
            .as_object()
            .expect("servers")
            .keys()
            .collect();
        assert_eq!(servers, ["p"]);
        assert_eq!(config.config().storage.dir, "~/.polybius");
        assert_eq!(config.try_storage_dir(), Err(NO_HOME_FAILURE.to_string()));
        assert_eq!(
            config.try_session_db_path(),
            Err(NO_HOME_FAILURE.to_string())
        );
        assert_eq!(
            config.personal_provider_file(),
            "~/.polybius/v2/provider_config.json"
        );
        assert_eq!(config.personal_layer_origin(), PersonalLayerOrigin::Empty);
        assert!(matches!(config.model(), ScreenModel::Default(_)));
        assert_eq!(
            config.save_default_selection(None),
            Err(NO_HOME_FAILURE.to_string())
        );
        // The project declares `ui.locale`: `/locale` writes it there without a home.
        let saved = config.save_locale(UiLocale::ZhCn).expect("project save");
        // R-ROOT-1 / R-ROOT-3: this program's file beside the original's.
        assert_eq!(
            saved.path,
            zc_shared::project_names::port_path(Path::new(&format!("{dir}/repo/zcode.json")))
                .display()
                .to_string()
        );

        // Absolute paths need no home; the personal file located by the data base variable is
        // read (the original's provider step skips `homedir()` then).
        let data = format!("{root}/data");
        write(
            &format!("{data}/.polybius/v2/provider_config.json"),
            PERSONAL_TWO,
        );
        let located = ScreenConfig::load_without_home(&inputs(&[
            ("ZCODE_SESSION_DB_PATH", "/abs/db.sqlite"),
            ("ZCODIUM_DATA_BASE_DIR", &data),
        ]));
        assert_eq!(
            located.try_session_db_path(),
            Ok("/abs/db.sqlite".to_string())
        );
        assert_eq!(
            located.personal_provider_file(),
            format!("{data}/.polybius/v2/provider_config.json")
        );
        assert_eq!(located.personal_layer_origin(), PersonalLayerOrigin::File);
        // The same resolution as with a home (`personal-two` of the model side probe: the
        // default's level `low` is not published, the registry fallback picks a/x2 enabled).
        let ScreenModel::Configured {
            selection: chosen,
            source,
            ..
        } = located.model()
        else {
            panic!("not configured: {:?}", located.notices());
        };
        assert_eq!(
            (*source, chosen),
            ("registry-fallback", &selection("a", "x2", Some("enabled")))
        );

        // Without a project locale the user file would be written: refused.
        let (_, _, bare) = probe_case(&format!("{root}/bare"), None, &[], "repo");
        let bare = ScreenConfig::load_without_home(&ScreenConfigInputs {
            working_directory: bare,
            ..ScreenConfigInputs::default()
        });
        assert_eq!(bare.locale_config_path(), Err(NO_HOME_FAILURE.to_string()));
        assert_eq!(
            bare.save_locale(UiLocale::ZhCn).map(|saved| saved.path),
            Err(NO_HOME_FAILURE.to_string())
        );
        assert_eq!(
            tree(&would_be_home),
            before,
            "nothing under the would-be home changed"
        );
        assert_eq!(
            std::fs::read_to_string(user_file(&would_be_home)).expect("kept"),
            r#"{"mcp":{"servers":{"u":{"command":"u"}}},"ui":{"theme":"dark"}}"#
        );
    }

    const EXPECTED_SAVES: &str = concat!(
        r##"
legacy-first	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210"]
legacy-first	1	result	{"providerId":"local","modelId":"m1","options":{"reasoningLevel":"disabled"}}
legacy-first	1	changed	true
legacy-first	1	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerConfigRules\": {\n      \"providerRules\": [\n        {\n          \"providerId\": \"local\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"openai-chat-completions\",\n              \"baseUrl\": \"http://127.0.0.1:8080/v1\"\n            },\n            \"personalModelIds\": [\n              \"m1\"\n            ],\n            \"modelOrder\": [\n              \"m1\"\n            ]\n          }\n        }\n      ]\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [\n        {\n          \"modelId\": \"m1\",\n          \"config\": {\n            \"properties\": {\n              \"contextWindow\": 32768\n            },\n            \"optionSpecs\": {\n              \"maxOutputTokens\": {\n                \"max\": 4096\n              }\n            }\n          },\n          \"providerId\": \"local\"\n        }\n      ],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"local\",\n      \"modelId\": \"m1\",\n      \"options\": {\n        \"reasoningLevel\": \"disabled\"\n      }\n    }\n  }\n}"
legacy-first	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:1205"]
legacy-first	2	result	{"providerId":"local","modelId":"m1","options":{"reasoningLevel":"enabled"}}
legacy-first	2	changed	true
legacy-first	2	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerConfigRules\": {\n      \"providerRules\": [\n        {\n          \"providerId\": \"local\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"openai-chat-completions\",\n              \"baseUrl\": \"http://127.0.0.1:8080/v1\"\n            },\n            \"personalModelIds\": [\n              \"m1\"\n            ],\n            \"modelOrder\": [\n              \"m1\"\n            ]\n          }\n        }\n      ]\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [\n        {\n          \"modelId\": \"m1\",\n          \"config\": {\n            \"properties\": {\n              \"contextWindow\": 32768\n            },\n            \"optionSpecs\": {\n              \"maxOutputTokens\": {\n                \"max\": 4096\n              }\n            }\n          },\n          \"providerId\": \"local\"\n        }\n      ],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"local\",\n      \"modelId\": \"m1\",\n      \"options\": {\n        \"reasoningLevel\": \"enabled\"\n      }\n    }\n  }\n}"
legacy-first	2	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:1204"]
legacy-first	3	result	null
legacy-first	3	changed	true
legacy-first	3	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerConfigRules\": {\n      \"providerRules\": [\n        {\n          \"providerId\": \"local\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"openai-chat-completions\",\n              \"baseUrl\": \"http://127.0.0.1:8080/v1\"\n            },\n            \"personalModelIds\": [\n              \"m1\"\n            ],\n            \"modelOrder\": [\n              \"m1\"\n            ]\n          }\n        }\n      ]\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [\n        {\n          \"modelId\": \"m1\",\n          \"config\": {\n            \"properties\": {\n              \"contextWindow\": 32768\n            },\n            \"optionSpecs\": {\n              \"maxOutputTokens\": {\n                \"max\": 4096\n              }\n            }\n          },\n          \"providerId\": \"local\"\n        }\n      ],\n      \"manualProviderModelRules\": []\n    }\n  }\n}"
legacy-first	3	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:1051"]
legacy-no-level	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210"]
legacy-no-level	1	result	{"providerId":"local","modelId":"m1"}
legacy-no-level	1	changed	true
legacy-no-level	1	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerConfigRules\": {\n      \"providerRules\": [\n        {\n          \"providerId\": \"local\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"openai-chat-completions\",\n              \"baseUrl\": \"http://127.0.0.1:8080/v1\"\n            },\n            \"personalModelIds\": [\n              \"m1\"\n            ],\n            \"modelOrder\": [\n              \"m1\"\n            ]\n          }\n        }\n      ]\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [\n        {\n          \"modelId\": \"m1\",\n          \"config\": {\n            \"properties\": {\n              \"contextWindow\": 32768\n            },\n            \"optionSpecs\": {\n              \"maxOutputTokens\": {\n                \"max\": 4096\n              }\n            }\n          },\n          \"providerId\": \"local\"\n        }\n      ],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"local\",\n      \"modelId\": \"m1\"\n    }\n  }\n}"
legacy-no-level	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:1140"]
personal-existing	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:644:862"]
personal-existing	1	result	{"providerId":"b","modelId":"y1","options":{"reasoningLevel":"enabled"}}
personal-existing	1	changed	true
personal-existing	1	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerConfigRules\": {\n      \"providerRules\": [\n        {\n          \"providerId\": \"a\",\n          \"providerName\": \"Server A\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"openai-chat-completions\",\n              \"baseUrl\": \"http://127.0.0.1:8081/v1\"\n            },\n            \"personalModelIds\": [\n              \"x1\",\n              \"x2\"\n            ],\n            \"modelOrder\": [\n              \"x2\",\n              \"x1\"\n            ]\n          }\n        },\n        {\n          \"providerId\": \"b\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"anthropic-messages\",\n              \"baseUrl\": \"http://127.0.0.1:8082\"\n            },\n            \"personalModelIds\": [\n              \"y1\"\n            ]\n          }\n        }\n      ]\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [\n        {\n          \"modelId\": \"x1\",\n          \"config\": {\n            \"properties\": {\n              \"contextWindow\": 65536\n            },\n            \"optionSpecs\": {\n              \"maxOutputTokens\": {\n                \"max\": 8192\n              }\n            }\n          },\n          \"providerId\": \"a\"\n        }\n      ],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"b\",\n      \"modelId\": \"y1\",\n      \"options\": {\n        \"reasoningLevel\": \"enabled\"\n      }\n    }\n  }\n}"
personal-existing	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:1712"]
personal-pretty	before	[".polybius:d:755",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:644:2438"]
personal-pretty	1	result	{"providerId":"a","modelId":"x2","options":{"reasoningLevel":"disabled"}}
personal-pretty	1	changed	true
personal-pretty	1	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerConfigRules\": {\n      \"providerRules\": [\n        {\n          \"providerId\": \"a\",\n          \"providerName\": \"Server A\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"openai-chat-completions\",\n              \"baseUrl\": \"http://127.0.0.1:8081/v1\"\n            },\n            \"personalModelIds\": [\n              \"x1\",\n              \"x2\"\n            ],\n            \"modelOrder\": [\n              \"x2\",\n              \"x1\"\n            ]\n          }\n        },\n        {\n          \"providerId\": \"b\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"anthropic-messages\",\n              \"baseUrl\": \"http://127.0.0.1:8082\"\n            },\n            \"personalModelIds\": [\n              \"y1\"\n            ]\n          }\n        }\n      ]\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [\n        {\n          \"modelId\": \"x1\",\n          \"config\": {\n            \"properties\": {\n              \"contextWindow\": 65536\n            },\n            \"optionSpecs\": {\n              \"maxOutputTokens\": {\n                \"max\": 8192\n              }\n            }\n          },\n          \"providerId\": \"a\"\n        }\n      ],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"a\",\n      \"modelId\": \"x2\",\n      \"options\": {\n        \"reasoningLevel\": \"disabled\"\n      }\n    }\n  }\n}"
personal-pretty	1	listing	[".polybius:d:755",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:1713"]
personal-broken	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:644:23"]
personal-broken	1	result	THROWS SyntaxError: Expected double-quoted property name in JSON at position 22 (line 1 column 23)
personal-broken	1	changed	false
personal-broken	1	text	"{ \"schemaVersion\": 1, }"
personal-broken	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:644:23"]
personal-future	before	[".polybius:d:755",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:644:862"]
"##,
        "personal-future\t1\tresult\tTHROWS UnsupportedProviderConfigVersionError: Provider Config schemaVersion 9 \u{9ad8}\u{4e8e}\u{5f53}\u{524d}\u{652f}\u{6301}\u{7684} 1\n",
        r##"
personal-future	1	changed	false
personal-future	1	text	"{\"schemaVersion\":9,\"config\":{\"providerConfigRules\":{\"providerRules\":[{\"providerId\":\"a\",\"providerName\":\"Server A\",\"config\":{\"group\":\"standard-personal\",\"access\":{\"type\":\"api-key\",\"apiKey\":\"placeholder-not-a-key\"},\"api\":{\"type\":\"openai-chat-completions\",\"baseUrl\":\"http://127.0.0.1:8081/v1\"},\"personalModelIds\":[\"x1\",\"x2\"],\"modelOrder\":[\"x2\",\"x1\"]}},{\"providerId\":\"b\",\"config\":{\"group\":\"standard-personal\",\"access\":{\"type\":\"api-key\",\"apiKey\":\"placeholder-not-a-key\"},\"api\":{\"type\":\"anthropic-messages\",\"baseUrl\":\"http://127.0.0.1:8082\"},\"personalModelIds\":[\"y1\"]}}]},\"modelConfigRules\":{\"providerModelRules\":[{\"providerId\":\"a\",\"modelId\":\"x1\",\"config\":{\"properties\":{\"contextWindow\":65536},\"optionSpecs\":{\"maxOutputTokens\":{\"max\":8192}}}}],\"manualProviderModelRules\":[]},\"defaultModelSelection\":{\"providerId\":\"a\",\"modelId\":\"x1\",\"options\":{\"reasoningLevel\":\"low\"}}}}"
personal-future	1	listing	[".polybius:d:755",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:644:862"]
legacy-broken	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:24"]
legacy-broken	1	result	THROWS SyntaxError: Expected double-quoted property name in JSON at position 23 (line 1 column 24)
legacy-broken	1	changed	false
legacy-broken	1	text	null
legacy-broken	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:24",".polybius/v2:d:755"]
legacy-zod	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:19"]
legacy-zod	1	result	THROWS ZodError: [\n  {\n    "code": "custom",\n    "path": [\n      "model"\n    ],\n    "message": "Model references must use provider/model format"\n  }\n]
legacy-zod	1	changed	false
legacy-zod	1	text	null
legacy-zod	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:19",".polybius/v2:d:755"]
legacy-unsupported	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:82"]
legacy-unsupported	1	result	{"providerId":"n","modelId":"m","options":{"reasoningLevel":"enabled"}}
legacy-unsupported	1	changed	true
legacy-unsupported	1	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerOrder\": [],\n    \"providerConfigRules\": {\n      \"providerRules\": []\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"n\",\n      \"modelId\": \"m\",\n      \"options\": {\n        \"reasoningLevel\": \"enabled\"\n      }\n    }\n  }\n}"
legacy-unsupported	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:82",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:379"]
legacy-template	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:124"]
legacy-template	1	result	{"providerId":"zai-api","modelId":"GLM-5.3","options":{"reasoningLevel":"max"}}
legacy-template	1	changed	true
legacy-template	1	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerConfigRules\": {\n      \"providerRules\": [\n        {\n          \"providerId\": \"zai-api\",\n          \"templateId\": \"zai-api\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            }\n          }\n        }\n      ]\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"zai-api\",\n      \"modelId\": \"GLM-5.3\",\n      \"options\": {\n        \"reasoningLevel\": \"max\"\n      }\n    }\n  }\n}"
legacy-template	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:124",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:654"]
nothing	before	[]
nothing	1	result	{"providerId":"x","modelId":"y","options":{"reasoningLevel":"high"}}
nothing	1	changed	true
nothing	1	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerOrder\": [],\n    \"providerConfigRules\": {\n      \"providerRules\": []\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"x\",\n      \"modelId\": \"y\",\n      \"options\": {\n        \"reasoningLevel\": \"high\"\n      }\n    }\n  }\n}"
nothing	1	listing	[".polybius:d:755",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:376"]
selection-invalid	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210"]
selection-invalid	1	result	THROWS ZodError: [\n  {\n    "origin": "string",\n    "code": "too_small",\n    "minimum": 1,\n    "inclusive": true,\n    "path": [\n      "config",\n      "defaultModelSelection",\n      "modelId"\n    ],\n    "message": "Too small: expected string to have >=1 characters"\n  }\n]
selection-invalid	1	changed	true
selection-invalid	1	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerConfigRules\": {\n      \"providerRules\": [\n        {\n          \"providerId\": \"local\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"openai-chat-completions\",\n              \"baseUrl\": \"http://127.0.0.1:8080/v1\"\n            },\n            \"personalModelIds\": [\n              \"m1\"\n            ],\n            \"modelOrder\": [\n              \"m1\"\n            ]\n          }\n        }\n      ]\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [\n        {\n          \"modelId\": \"m1\",\n          \"config\": {\n            \"properties\": {\n              \"contextWindow\": 32768\n            },\n            \"optionSpecs\": {\n              \"maxOutputTokens\": {\n                \"max\": 4096\n              }\n            }\n          },\n          \"providerId\": \"local\"\n        }\n      ],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"local\",\n      \"modelId\": \"m1\"\n    }\n  }\n}"
selection-invalid	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:1140"]
selection-invalid	2	result	{"providerId":"local","modelId":"m1","options":{}}
selection-invalid	2	changed	true
selection-invalid	2	text	"{\n  \"schemaVersion\": 1,\n  \"config\": {\n    \"providerConfigRules\": {\n      \"providerRules\": [\n        {\n          \"providerId\": \"local\",\n          \"config\": {\n            \"group\": \"standard-personal\",\n            \"access\": {\n              \"type\": \"api-key\",\n              \"apiKey\": \"placeholder-not-a-key\"\n            },\n            \"api\": {\n              \"type\": \"openai-chat-completions\",\n              \"baseUrl\": \"http://127.0.0.1:8080/v1\"\n            },\n            \"personalModelIds\": [\n              \"m1\"\n            ],\n            \"modelOrder\": [\n              \"m1\"\n            ]\n          }\n        }\n      ]\n    },\n    \"modelConfigRules\": {\n      \"providerModelRules\": [\n        {\n          \"modelId\": \"m1\",\n          \"config\": {\n            \"properties\": {\n              \"contextWindow\": 32768\n            },\n            \"optionSpecs\": {\n              \"maxOutputTokens\": {\n                \"max\": 4096\n              }\n            }\n          },\n          \"providerId\": \"local\"\n        }\n      ],\n      \"manualProviderModelRules\": []\n    },\n    \"defaultModelSelection\": {\n      \"providerId\": \"local\",\n      \"modelId\": \"m1\",\n      \"options\": {}\n    }\n  }\n}"
selection-invalid	2	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210",".polybius/v2:d:755",".polybius/v2/provider_config.json:f:600:1161"]
locale-llama	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:210"]
locale-llama	1	result	{"locale":"zh-CN","path":"<FILE>"}
locale-llama	1	text	"{\n  \"provider\": {\n    \"local\": {\n      \"kind\": \"openai-compatible\",\n      \"options\": {\n        \"baseURL\": \"http://127.0.0.1:8080/v1\",\n        \"apiKey\": \"placeholder-not-a-key\"\n      },\n      \"models\": {\n        \"m1\": {\n          \"limit\": {\n            \"context\": 32768,\n            \"output\": 4096\n          }\n        }\n      }\n    }\n  },\n  \"model\": \"local/m1\",\n  \"ui\": {\n    \"locale\": \"zh-CN\"\n  }\n}\n"
locale-llama	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:600:399"]
locale-nothing	before	[]
locale-nothing	1	result	{"locale":"en-US","path":"<FILE>"}
locale-nothing	1	text	"{\n  \"ui\": {\n    \"locale\": \"en-US\"\n  }\n}\n"
locale-nothing	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:600:40"]
locale-broken	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:30"]
locale-broken	1	result	THROWS Error: Unable to parse config file as JSON: <ROOT>/locale-broken/.polybius/cli/config.json
locale-broken	1	text	"{ \"ui\": { \"theme\": \"dark\" }, }"
locale-broken	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:30"]
locale-ui-kept	before	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:644:60"]
locale-ui-kept	1	result	{"locale":"zh-CN","path":"<FILE>"}
locale-ui-kept	1	text	"{\n  \"ui\": {\n    \"theme\": \"light\",\n    \"locale\": \"zh-CN\"\n  },\n  \"model\": \"local/m1\"\n}\n"
locale-ui-kept	1	listing	[".polybius:d:755",".polybius/cli:d:755",".polybius/cli/config.json:f:600:85"]
"##,
    );
}
