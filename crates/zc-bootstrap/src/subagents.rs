//! Port of `apps/zcode-cli/packages/bootstrap/src/subagents.ts` (313 lines): the subagents the user
//! and the project wrote as Markdown files, and those that plugins bring.
//!
//! THE PORT'S OWN RULE (R-ROOT-1, project level): a project's agents are read from this program's
//! directory of the project and then from the original's; of two profiles with one name the one
//! under the original's directory is left out.
//!
//! DIFFERENCE OF FORM: the original starts all reads at once and fails with the first that fails;
//! here they are made one after the other, and the first in their order fails the load.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use serde_json::{Value, json};
use zc_adapters::config::file_config_adapter::js_json_parse;
use zc_adapters::plugins::source_errors::PluginError;
use zc_adapters::skills::roots::{basename, dirname, join, resolve_path};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::plugins::index::{PluginComponentKind, PluginMetadata};
use zc_json::number::is_js_whitespace;
use zc_libs::fsx::io_error_code;
use zc_libs::locale_compare::{CompareOptions, locale_compare};
use zc_rt::CancelToken;
use zc_shared::errors::SharedError;
use zc_shared::model_selection::{ModelSelection, model_selection_schema};
use zc_shared::node::subagent_markdown_migration::{
    migrate_subagent_state_file, migrate_user_subagent_markdown,
};
use zc_shared::project_names::{listed_directories, port_path};
use zc_shared::subagent_profile::{AgentProfile, AgentProfileParseDiagnostic, AgentProfileSource};
use zc_shared::subagent_profile_parser::{
    ParseAgentProfileInput, parse_agent_profile_from_markdown,
};
use zc_shared::subagent_runtime_config::{
    BuiltInModelSelectionOverrides, ResolvedSubagentRuntimeProfiles, SubagentRuntimeState,
};
use zc_shared::subagents_types::{
    create_plugin_agent_state_id, parse_plugin_subagent_model_selection_overrides,
};

use crate::runtime_subagents::contract::{
    RuntimeSubagentConfiguration, RuntimeSubagentDocument, RuntimeSubagentDocumentSource,
};
use crate::runtime_subagents::index::{ParsedRuntimeSubagentConfig, parse_runtime_subagent_config};

const AGENTS_DIR: &str = "agents";

const RESERVED_AGENT_NAMES: [&str; 2] = ["general-purpose", "Explore"];

/// Where [`load_zcode_agent_profiles`] looks.
#[derive(Clone, Copy)]
pub struct LoadZCodeAgentProfilesInput<'a> {
    /// Hears about the files that are not right.
    pub logger: Option<&'a dyn Logger>,
    /// The data root.
    pub storage_root: &'a str,
    /// The project.
    pub working_directory: &'a str,
    /// The directories added to the session.
    pub additional_directories: &'a [String],
}

/// The profiles, what was wrong, and the models the user chose for agents that are not files of
/// theirs.
pub type LoadZCodeAgentProfilesResult = ParsedRuntimeSubagentConfig;

/// The plugins whose agents are loaded.
#[derive(Clone, Copy)]
pub struct LoadPluginAgentProfilesInput<'a> {
    /// Hears about the files that are not right.
    pub logger: Option<&'a dyn Logger>,
    /// The plugins of the start.
    pub plugins: &'a [PluginMetadata],
    /// The names that a plugin's agent does not get without its plugin's name.
    pub reserved_profile_names: &'a [String],
    /// From the snapshot of the start, after the storage was migrated; the loader of the plugins
    /// reads no file for them and asks no account.
    pub model_selection_overrides: &'a [(String, ModelSelection)],
}

/// An agent of a plugin, read.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPluginAgentProfile {
    /// Its name without the plugin's.
    pub bare_name: String,
    /// Its plugin.
    pub plugin: PluginMetadata,
    /// The profile, still under the bare name.
    pub profile: AgentProfile,
}

/// What [`load_plugin_agent_templates`] answers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PluginAgentTemplates {
    /// The agents, in the order of the plugins.
    pub profiles: Vec<ParsedPluginAgentProfile>,
    /// What was wrong with their files.
    pub diagnostics: Vec<AgentProfileParseDiagnostic>,
}

/// The user's and the project's agents, and those of the directories added to the session. The
/// user's files and the state file are migrated in place first.
pub fn load_zcode_agent_profiles(
    input: LoadZCodeAgentProfilesInput<'_>,
    cancel: &CancelToken,
) -> Result<LoadZCodeAgentProfilesResult, SharedError> {
    let user_root = join(input.storage_root, AGENTS_DIR);
    let migration = migrate_user_subagent_markdown(&user_root, cancel);
    migrate_subagent_state_file(&agent_state_path(input.storage_root), cancel)?;

    let mut roots = vec![AgentRoot {
        path: user_root,
        source: RuntimeSubagentDocumentSource::User,
        namespace: None,
    }];
    let mut add_project = |directory: &str, namespace: Option<String>| {
        for path in listed_directories(Path::new(directory), &[AGENTS_DIR]) {
            roots.push(AgentRoot {
                path: path.to_string_lossy().into_owned(),
                source: RuntimeSubagentDocumentSource::Project,
                namespace: namespace.clone(),
            });
        }
    };
    add_project(input.working_directory, None);
    let current = std::env::current_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let mut seen = vec![resolve_path(&current, input.working_directory)];
    for directory in input.additional_directories {
        let directory = resolve_path(&current, directory);
        if seen.contains(&directory) {
            continue;
        }
        add_project(&directory, Some(basename(&directory)));
        seen.push(directory);
    }

    let mut diagnostics = Vec::new();
    for failure in migration.failures {
        if let Some(logger) = input.logger {
            let context = log_context([
                ("path", json!(failure.path)),
                ("error", json!(format!("Error: {}", failure.error))),
            ]);
            logger.warn("Subagent Markdown migration failed", Some(&context));
        }
        diagnostics.push(AgentProfileParseDiagnostic {
            code: "agent_read_failed".to_string(),
            message: "Subagent Markdown migration failed; original file preserved".to_string(),
            path: Some(failure.path),
        });
    }

    let state = read_agent_state(input.storage_root);
    let mut documents = Vec::new();
    for root in roots {
        for path in list_markdown_files(&root.path)? {
            cancel.check()?;
            documents.push(RuntimeSubagentDocument {
                content: read_text(&path)?,
                path,
                namespace: root.namespace.clone(),
                source: root.source,
            });
        }
    }
    let mut parsed =
        parse_runtime_subagent_config(&RuntimeSubagentConfiguration { documents, state });
    leave_out_replaced_profiles(&mut parsed.resolved.profiles);
    if let Some(logger) = input.logger {
        for diagnostic in &parsed.diagnostics {
            let context = log_context(diagnostic_members(diagnostic));
            logger.warn("Agent profile diagnostic", Some(&context));
        }
    }
    diagnostics.append(&mut parsed.diagnostics);
    parsed.diagnostics = diagnostics;
    Ok(parsed)
}

/// The agents of the enabled plugins, read from their files.
pub fn load_plugin_agent_templates(
    plugins: &[PluginMetadata],
    logger: Option<&dyn Logger>,
) -> PluginAgentTemplates {
    let mut templates = PluginAgentTemplates::default();
    for plugin in plugins.iter().filter(|plugin| plugin.enabled) {
        let mut groups = plugin.components.iter();
        let agents = groups.find(|group| group.kind == PluginComponentKind::Agent);
        for agent in agents.into_iter().flat_map(|group| &group.items) {
            let directory = join(&plugin.root_path, AGENTS_DIR);
            let file_path = join(&directory, &format!("{}.md", agent.name));
            let (diagnostic, parsed) = parse_plugin_agent_profile(&file_path, logger, plugin);
            templates.diagnostics.extend(diagnostic);
            templates.profiles.extend(parsed);
        }
    }
    templates
}

/// The profiles of the plugins' agents: each under its plugin's name, and under its bare name too
/// when no other agent has that.
pub fn resolve_plugin_agent_profiles(
    input: &LoadPluginAgentProfilesInput<'_>,
    templates: &PluginAgentTemplates,
) -> LoadZCodeAgentProfilesResult {
    let mut diagnostics = templates.diagnostics.clone();
    let is_reserved = |name: &str| {
        RESERVED_AGENT_NAMES.contains(&name)
            || input.reserved_profile_names.iter().any(|item| item == name)
    };
    let bare_name_counts = count_bare_profile_names(&templates.profiles);
    let mut profiles = Vec::new();
    for parsed in &templates.profiles {
        let id = create_plugin_agent_state_id(&parsed.plugin.id, &parsed.bare_name);
        let mut overrides = input.model_selection_overrides.iter();
        // The whole selection is replaced before the alias is made, so that the two names of one
        // agent never use different models or levels.
        let mut canonical = namespace_plugin_agent_profile(parsed);
        if let Some((_, selection)) = overrides.find(|(key, _)| *key == id) {
            canonical.model_selection = Some(selection.clone());
        }
        profiles.push(canonical.clone());

        let bare_name = js_trim(&parsed.bare_name);
        let count = bare_name_counts.get(bare_name).copied().unwrap_or(0);
        let reason = if is_reserved(bare_name) {
            "conflicts with an existing profile"
        } else if count > 1 {
            "is ambiguous"
        } else {
            profiles.push(AgentProfile {
                name: bare_name.to_string(),
                ..canonical
            });
            continue;
        };
        diagnostics.push(AgentProfileParseDiagnostic {
            code: "agent_ambiguous_name".to_string(),
            message: format!(
                "Plugin agent bare name {reason}; use {}: {bare_name}",
                canonical.name
            ),
            path: canonical.path,
        });
    }

    if let Some(logger) = input.logger {
        let context = log_context([
            ("diagnosticCount", json!(diagnostics.len())),
            ("profileCount", json!(profiles.len())),
        ]);
        logger.debug("Plugin agent profiles loaded", Some(&context));
    }
    LoadZCodeAgentProfilesResult {
        resolved: ResolvedSubagentRuntimeProfiles {
            profiles,
            built_in_model_selection_overrides: BuiltInModelSelectionOverrides::default(),
            plugin_agent_model_selection_overrides: Vec::new(),
        },
        diagnostics,
    }
}

fn parse_plugin_agent_profile(
    file_path: &str,
    logger: Option<&dyn Logger>,
    plugin: &PluginMetadata,
) -> (
    Option<AgentProfileParseDiagnostic>,
    Option<ParsedPluginAgentProfile>,
) {
    let content = match read_text(file_path) {
        Ok(content) => content,
        Err(error) => {
            let diagnostic = AgentProfileParseDiagnostic {
                code: "agent_read_failed".to_string(),
                message: error.to_string(),
                path: Some(file_path.to_string()),
            };
            return (Some(diagnostic), None);
        }
    };
    let result = parse_agent_profile_from_markdown(ParseAgentProfileInput {
        content: &content,
        path: Some(file_path),
        source: AgentProfileSource::User,
    });
    if let (Some(diagnostic), Some(logger)) = (&result.diagnostic, logger) {
        let context = log_context([
            ("code", json!(diagnostic.code)),
            ("message", json!(diagnostic.message)),
            ("path", json!(file_path)),
            ("pluginId", json!(plugin.id)),
        ]);
        logger.warn("Plugin agent profile diagnostic", Some(&context));
    }
    let parsed = result.profile.map(|profile| ParsedPluginAgentProfile {
        bare_name: profile.name.clone(),
        plugin: plugin.clone(),
        // A plugin's profile is parsed as a user's, so its permissionMode counts as it is written;
        // bypassPermissions would let the session it is delegated to run without questions while
        // its parent asks them. One rule for every plugin, the official ones too: what it declares
        // can only narrow the mode of the parent session.
        profile: AgentProfile {
            permission_mode_restrict_only: Some(true),
            ..profile
        },
    });
    (result.diagnostic, parsed)
}

fn namespace_plugin_agent_profile(parsed: &ParsedPluginAgentProfile) -> AgentProfile {
    AgentProfile {
        name: format!("{}:{}", parsed.plugin.name, parsed.bare_name),
        ..parsed.profile.clone()
    }
}

fn count_bare_profile_names(profiles: &[ParsedPluginAgentProfile]) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for parsed in profiles {
        *counts.entry(js_trim(&parsed.bare_name)).or_insert(0) += 1;
    }
    counts
}

/// What the user switched off and chose; nothing when the file is missing or is not JSON.
fn read_agent_state(storage_root: &str) -> SubagentRuntimeState {
    let state = std::fs::read(agent_state_path(storage_root)).ok();
    let state = state.and_then(|bytes| js_json_parse(&String::from_utf8_lossy(&bytes)).ok());
    let state = state.unwrap_or_default();
    let ids = state["disabledAgentIds"].as_array().into_iter().flatten();
    let ids = ids.filter_map(Value::as_str);
    SubagentRuntimeState {
        disabled_agent_ids: ids
            .filter(|id| !js_trim(id).is_empty())
            .map(str::to_string)
            .collect(),
        built_in_model_selection_overrides: normalize_built_in_selection_overrides(
            &state["builtInModelSelectionOverrides"],
        ),
        plugin_agent_model_selection_overrides: parse_plugin_subagent_model_selection_overrides(
            &state["pluginAgentModelSelectionOverrides"],
        ),
    }
}

fn normalize_built_in_selection_overrides(structured: &Value) -> BuiltInModelSelectionOverrides {
    let selection = |name: &str| {
        let parsed = model_selection_schema().parse(structured.get(name)?).ok()?;
        serde_json::from_value(parsed).ok()
    };
    BuiltInModelSelectionOverrides {
        explore: selection("Explore"),
        general_purpose: selection("general-purpose"),
    }
}

/// The Markdown files that stand directly in a directory, as the host and the settings read them;
/// plugins have an entry of their own.
fn list_markdown_files(root: &str) -> Result<Vec<String>, SharedError> {
    let failed = |error: &io::Error| read_error(error, "scandir", root);
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if matches!(io_error_code(&error), Some("ENOENT" | "ENOTDIR")) => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(failed(&error)),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| failed(&error))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry.file_type().map_err(|error| failed(&error))?;
        if kind.is_file() && is_markdown_name(&name) {
            names.push(name);
        }
    }
    // node lists a directory by the bytes of the names; paths that compare equal keep that order.
    names.sort();
    let mut paths: Vec<String> = names.iter().map(|name| join(root, name)).collect();
    paths.sort_by(|left, right| locale_compare(left, right, CompareOptions::default()));
    Ok(paths)
}

/// `/\.(md|markdown)$/iu`: with both flags the Kelvin sign is a `k` too.
fn is_markdown_name(name: &str) -> bool {
    let name = name.replace('\u{212a}', "k").to_ascii_lowercase();
    name.ends_with(".md") || name.ends_with(".markdown")
}

/// A directory with agents in it.
struct AgentRoot {
    path: String,
    source: RuntimeSubagentDocumentSource,
    namespace: Option<String>,
}

/// Leaves out a project's profile that stands under the original's name of the directory while one
/// of the same name stands under this program's.
fn leave_out_replaced_profiles(profiles: &mut Vec<AgentProfile>) {
    let key = |profile: &AgentProfile| {
        let path = profile.path.as_deref().unwrap_or_default();
        (dirname(path), profile.name.clone())
    };
    let present: HashSet<(String, String)> = profiles.iter().map(key).collect();
    profiles.retain(|profile| {
        let (root, name) = key(profile);
        let ported = port_path(Path::new(&root)).to_string_lossy().into_owned();
        profile.source != AgentProfileSource::Project
            || ported == root
            || !present.contains(&(ported, name))
    });
}

fn agent_state_path(storage_root: &str) -> String {
    join(&join(storage_root, "v2"), "agents-state.json")
}

/// `readFile(path, "utf8")`.
fn read_text(path: &str) -> Result<String, SharedError> {
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|error| read_error(&error, "open", path))
}

fn read_error(error: &io::Error, syscall: &str, path: &str) -> SharedError {
    SharedError::message(PluginError::system(error, syscall, path).to_string())
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

fn diagnostic_members(
    diagnostic: &AgentProfileParseDiagnostic,
) -> impl IntoIterator<Item = (&'static str, Value)> {
    let path = diagnostic.path.as_ref().map(|path| ("path", json!(path)));
    [
        ("code", json!(diagnostic.code)),
        ("message", json!(diagnostic.message)),
    ]
    .into_iter()
    .chain(path)
}

fn log_context(members: impl IntoIterator<Item = (&'static str, Value)>) -> LogContext {
    LogContext {
        module: Some("bootstrap.subagents".to_string()),
        extra: members
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
        ..LogContext::default()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};

    use serde_json::{Map, Value, json};
    use zc_shared::project_names::{ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME};

    use super::*;
    use crate::startup_logging::tests::Recorder;

    /// The rows of a kind of subagents_probe.out.
    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../lanes/t23/subagents_probe.out")
            .lines()
            .map(|line| line.replace("PROJECTDIR", PROJECT_DIR_NAME))
            .map(|line| serde_json::from_str::<Value>(&line).expect("a JSON row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn members(value: &Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    fn chmod(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("the mode is set");
    }

    /// The tree of a row in a new directory beside the test executable.
    fn plant(name: &str, tree: &Value) -> PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let parent = exe.parent().expect("the executable stands in a directory");
        let place = parent.join(format!("subagents-{name}-{}", std::process::id()));
        for directory in ["home", "work"] {
            fs::create_dir_all(place.join(directory)).expect("a directory");
        }
        for directory in tree["dirs"].as_array().into_iter().flatten() {
            let directory = directory.as_str().expect("a path");
            fs::create_dir_all(place.join(directory)).expect("a directory");
        }
        for (path, text) in members(&tree["files"]) {
            let path = place.join(path);
            fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
            fs::write(path, text.as_str().expect("a text")).expect("a file");
        }
        for (path, target) in members(&tree["links"]) {
            symlink(target.as_str().expect("a path"), place.join(path)).expect("a link");
        }
        for (path, mode) in members(&tree["modes"]) {
            let mode = u32::from_str_radix(mode.as_str().expect("a mode"), 8);
            chmod(&place.join(path), mode.expect("an octal number"));
        }
        place
    }

    /// Makes everything readable again.
    fn open_up(place: &Path, tree: &Value) {
        for path in members(&tree["modes"]).keys() {
            chmod(&place.join(path), 0o755);
        }
    }

    /// The first place that differs.
    fn first_difference(at: &str, left: &Value, right: &Value) -> Option<String> {
        if left == right {
            return None;
        }
        let inner = match (left, right) {
            (Value::Object(left), Value::Object(right)) => {
                let mut keys = left.keys().chain(right.keys());
                keys.find_map(|key| {
                    let side = |map: &Map<String, Value>| map.get(key).cloned().unwrap_or_default();
                    first_difference(&format!("{at}.{key}"), &side(left), &side(right))
                })
            }
            (Value::Array(left), Value::Array(right)) if left.len() == right.len() => {
                let mut pairs = left.iter().zip(right).enumerate();
                pairs.find_map(|(index, (left, right))| {
                    first_difference(&format!("{at}[{index}]"), left, right)
                })
            }
            _ => None,
        };
        Some(inner.unwrap_or_else(|| at.to_string()))
    }

    fn masked(value: Value, place: &Path) -> Value {
        let text = value.to_string();
        let text = text.replace(&place.display().to_string(), "SCRATCH");
        serde_json::from_str(&text).expect("a JSON value")
    }

    fn answer(result: &LoadZCodeAgentProfilesResult) -> Value {
        let mut answer = crate::runtime_subagents::index::tests::members(&result.resolved);
        answer["diagnostics"] = json!(result.diagnostics);
        answer
    }

    #[test]
    fn files_are_loaded_as_in_the_original() {
        let rows = rows("load");
        assert_eq!(rows.len(), 24);
        let mut wrong = Vec::new();
        for row in rows {
            let name = row["name"].as_str().expect("a name");
            let place = plant(name, &row["tree"]);
            let path = |path: &str| format!("{}/{path}", place.display());
            let additional = row["additional"].as_array().expect("a list").iter();
            let additional: Vec<String> = additional
                .map(|added| path(added.as_str().expect("a path")))
                .collect();
            let logger = Recorder::default();
            let input = LoadZCodeAgentProfilesInput {
                logger: Some(&logger),
                storage_root: &path("home"),
                working_directory: &path("work"),
                additional_directories: &additional,
            };
            let result = load_zcode_agent_profiles(input, &CancelToken::new());
            open_up(&place, &row["tree"]);
            let files = members(&row["tree"]["files"]);
            let changed = files.into_iter().filter_map(|(file, before)| {
                let now = json!(fs::read_to_string(place.join(&file)).expect("the file"));
                (now != before).then_some((file, now))
            });
            let mut got = json!({
                "logs": *logger.0.lock().expect("the events"),
                "changed": changed.collect::<Map<_, _>>(),
            });
            match result {
                Ok(result) => got["answer"] = answer(&result),
                Err(error) => got["error"] = json!(["Error", error.to_string()]),
            }
            let got = masked(got, &place);
            let expected = members(&row).into_iter();
            let asked = ["logs", "changed", "answer", "error"];
            let expected = expected.filter(|(key, _)| asked.contains(&key.as_str()));
            let expected = Value::Object(expected.collect());
            wrong.extend(first_difference(name, &got, &expected));
            fs::remove_dir_all(&place).expect("the directory of the case goes");
        }
        assert!(
            wrong.is_empty(),
            "{} rows: {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(5)]
        );
    }

    /// `[name, enabled, root, agents]` of a row.
    fn plugin(row: &Value, place: &Path) -> PluginMetadata {
        let name = row[0].as_str().expect("a name");
        let root = row[2].as_str().expect("a path");
        let mut components = Vec::new();
        if let Some(agents) = row[3].as_array() {
            let agents = agents.iter().map(|agent| json!({ "name": agent }));
            components.push(json!({ "kind": "skill", "items": [{ "name": "a" }] }));
            components.push(json!({ "kind": "agent", "items": agents.collect::<Vec<_>>() }));
        }
        serde_json::from_value(json!({
            "id": format!("{name}@m"), "name": name, "enabled": row[1],
            "rootPath": place.join(root), "components": components,
            "commandRootCount": 0, "dataPath": "", "declaredMcpServerNames": [], "hookDetails": [],
            "manifestPath": "", "marketplace": "m", "mcpServerNames": [], "skillCount": 0,
            "skillRootCount": 0, "source": "official",
        }))
        .expect("the metadata of a plugin")
    }

    #[test]
    fn agents_of_plugins_are_loaded_as_in_the_original() {
        let rows = rows("plugins");
        assert_eq!(rows.len(), 16);
        let mut wrong = Vec::new();
        for row in rows {
            let name = row["name"].as_str().expect("a name");
            let place = plant(&format!("plugins-{name}"), &row["tree"]);
            let plugins = row["plugins"].as_array().expect("the plugins").iter();
            let plugins: Vec<PluginMetadata> = plugins.map(|row| plugin(row, &place)).collect();
            let reserved: Vec<String> =
                serde_json::from_value(row["reserved"].clone()).expect("names");
            let overrides = members(&row["overrides"]).into_iter();
            let overrides: Vec<(String, ModelSelection)> = overrides
                .map(|(id, value)| (id, serde_json::from_value(value).expect("a selection")))
                .collect();
            let logger = Recorder::default();
            let templates = load_plugin_agent_templates(&plugins, Some(&logger));
            let input = LoadPluginAgentProfilesInput {
                logger: Some(&logger),
                plugins: &plugins,
                reserved_profile_names: &reserved,
                model_selection_overrides: &overrides,
            };
            let result = resolve_plugin_agent_profiles(&input, &templates);
            open_up(&place, &row["tree"]);
            let profiles = templates.profiles.iter();
            let profiles = profiles
                .map(|parsed| json!([parsed.bare_name, parsed.plugin.name, parsed.profile]));
            let got = json!({
                "templates": {
                    "profiles": profiles.collect::<Vec<_>>(),
                    "diagnostics": templates.diagnostics,
                },
                "answer": answer(&result),
                "logs": *logger.0.lock().expect("the events"),
            });
            let expected = json!({
                "templates": row["templates"], "answer": row["answer"], "logs": row["logs"],
            });
            wrong.extend(first_difference(name, &masked(got, &place), &expected));
            fs::remove_dir_all(&place).expect("the directory of the case goes");
        }
        assert!(
            wrong.is_empty(),
            "{} rows: {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(5)]
        );
    }

    /// The port's own rule; the original knows one name of the directory and has no such row.
    #[test]
    fn a_project_agent_under_this_programs_name_replaces_the_one_under_the_originals() {
        let text =
            |name: &str, body: &str| format!("---\nname: {name}\ndescription: d\n---\n{body}");
        let (own, old) = (PROJECT_DIR_NAME, ORIGINAL_PROJECT_DIR_NAME);
        let mut files = Map::new();
        for (path, content) in [
            ("home/agents/a.md".to_string(), text("a", "user")),
            (format!("work/{own}/agents/a.md"), text("a", "own")),
            (format!("work/{old}/agents/a.md"), text("a", "old")),
            (format!("work/{old}/agents/b.md"), text("b", "old")),
            (format!("more/{old}/agents/a.md"), text("a", "added")),
        ] {
            files.insert(path, json!(content));
        }
        let place = plant("own-rule", &json!({ "files": files }));
        let path = |path: &str| format!("{}/{path}", place.display());
        let input = LoadZCodeAgentProfilesInput {
            logger: None,
            storage_root: &path("home"),
            working_directory: &path("work"),
            additional_directories: &[path("more")],
        };
        let result = load_zcode_agent_profiles(input, &CancelToken::new()).expect("the agents");
        let found = result.resolved.profiles.iter();
        let found: Vec<(&str, &str)> = found
            .map(|profile| (profile.name.as_str(), profile.system_prompt.as_str()))
            .collect();
        let expected = [
            ("a", "user"),
            ("a", "own"),
            ("b", "old"),
            ("more/a", "added"),
        ];
        assert_eq!(found, expected);
        fs::remove_dir_all(&place).expect("the directory of the case goes");
    }
}
