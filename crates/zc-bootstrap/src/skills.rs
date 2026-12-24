//! Port of `apps/zcode-cli/packages/bootstrap/src/skills.ts` (131 lines): the skills of a
//! workspace, those of its plugins and of the bundled pack included.
//!
//! DIFFERENCES OF FORM: what the original takes from its process is [`ZCodePluginsHost`]; an
//! error of the plugins or of the pack becomes a [`PortError`] with the same text.
//!
//! READ, NOT PROBED: such an error; it goes through as it is.

use std::sync::Arc;

use serde::Serialize;
use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
use zc_adapters::skills::index::{
    NodeSkillAdapter, NodeSkillAdapterOptions, create_node_skill_adapter,
};
use zc_adapters::skills::roots::{SkillRootResolutionOptions, join, resolve_path};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::logging::logger::Logger;
use zc_contracts::skills::index::{
    SkillContent, SkillDiagnostic, SkillDiscoverRequest, SkillLoadOutcome, SkillLoadRequest,
    SkillOperationOptions, SkillPort,
};
use zc_rt::CancelToken;
use zc_shared::runtime_env::EnvRecord;

use crate::app::bundled_skills::{ResolveBundledSkillRootsOptions, resolve_bundled_skill_roots};
use crate::app::paths::get_cli_storage_root;
use crate::app::visualize_skill_gate::filter_visualize_skill_roots;
use crate::plugins::{ResolveZCodePluginsOptions, ZCodePluginsHost, resolve_zcode_plugins};
use crate::skill_command_overrides::collect_disabled_paths;

/// Where the skills are looked for; every member has a default.
#[derive(Clone, Default)]
pub struct ListZCodeSkillsOptions {
    /// The environment (default: the process's).
    pub env: Option<EnvRecord>,
    /// Keeps the skill of the plugin `visualize`: for the draft directory of a protocol host, never
    /// for the command line.
    pub include_visualize: bool,
    pub logger: Option<Arc<dyn Logger>>,
    /// An explicit project configuration file.
    pub project_config_path: Option<String>,
    /// Leaves the user's configuration out.
    pub skip_user_config: bool,
    /// The user's configuration file.
    pub user_config_path: Option<String>,
    /// The workspace (default: the working directory).
    pub working_directory: Option<String>,
}

/// A skill with what went wrong while the skills were read.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZCodeSkillInspection {
    pub diagnostics: Vec<SkillDiagnostic>,
    pub skill: SkillContent,
}

struct SkillDiscovery {
    /// `None` when the configuration turns the skills off.
    skill_port: Option<NodeSkillAdapter>,
    working_directory: String,
}

impl SkillDiscovery {
    fn new(
        options: &ListZCodeSkillsOptions,
        host: &ZCodePluginsHost,
    ) -> Result<SkillDiscovery, PortError> {
        let working_directory = resolve_path(
            &host.marketplaces.cwd,
            options.working_directory.as_deref().unwrap_or_default(),
        );
        let env = options.env.as_ref().unwrap_or(&host.marketplaces.env);
        let env = env.iter();
        let config_result = Arc::new(create_config(&ConfigFactoryOptions {
            env: env
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            project_config_path: options.project_config_path.clone(),
            working_directory: Some(working_directory.clone()),
            skip_user_config: options.skip_user_config,
            user_config_path: options.user_config_path.clone(),
            home: host.home.clone(),
            ..ConfigFactoryOptions::default()
        }));
        let config = &config_result.config;
        if !config.features.skill || !config.skills.enabled {
            return Ok(SkillDiscovery {
                skill_port: None,
                working_directory,
            });
        }
        let plugin_options = ResolveZCodePluginsOptions {
            config_result: Some(config_result.clone()),
            env: options.env.clone(),
            logger: options.logger.clone(),
            project_config_path: options.project_config_path.clone(),
            skip_user_config: options.skip_user_config,
            user_config_path: options.user_config_path.clone(),
            working_directory: Some(working_directory.clone()),
            ..ResolveZCodePluginsOptions::default()
        };
        let plugins = resolve_zcode_plugins(&plugin_options, host)
            .map_err(|error| PortError::failed(error.message))?;

        // The pack's root stands beside those of the plugins: the list of the command line, the
        // directory of references and the runtime all see the same skills.
        let storage_root = resolve_path(&host.marketplaces.cwd, &config.storage.dir);
        let bundled_options = ResolveBundledSkillRootsOptions {
            cli_storage_root: get_cli_storage_root(&storage_root),
            logger: options.logger.clone(),
        };
        let bundled_roots = resolve_bundled_skill_roots(&bundled_options, &host.bundled)
            .map_err(|error| PortError::failed(error.message))?;
        let mut roots =
            filter_visualize_skill_roots(&plugins.skill_roots, options.include_visualize);
        roots.extend(bundled_roots);
        // The adapter takes `~/` for the home of the process; here it is the host's.
        let extra_roots = config.skills.roots.iter();
        let extra_roots = extra_roots.map(|root| match root.strip_prefix("~/") {
            Some(below_home) => join(&host.home, below_home),
            None => root.clone(),
        });
        let skill_port = create_node_skill_adapter(NodeSkillAdapterOptions {
            roots: SkillRootResolutionOptions {
                home_directory: Some(host.home.clone()),
                extra_roots: Some(extra_roots.collect()),
                extra_resolved_roots: Some(roots),
                ..SkillRootResolutionOptions::default()
            },
            disabled_paths: collect_disabled_paths(Some(&config.skill_overrides)),
        });
        Ok(SkillDiscovery {
            skill_port: Some(skill_port),
            working_directory,
        })
    }

    fn discover(&self, skill_port: &NodeSkillAdapter) -> Result<SkillLoadOutcome, PortError> {
        let request = SkillDiscoverRequest {
            working_directory: self.working_directory.clone(),
            roots: None,
            trace: None,
        };
        let options = SkillOperationOptions::default();
        skill_port.discover_skills(&request, &options, &CancelToken::new())
    }
}

/// The skills and what went wrong while they were read; nothing when they are turned off.
pub fn list_zcode_skills(
    options: &ListZCodeSkillsOptions,
    host: &ZCodePluginsHost,
) -> Result<SkillLoadOutcome, PortError> {
    let discovery = SkillDiscovery::new(options, host)?;
    match &discovery.skill_port {
        Some(skill_port) => discovery.discover(skill_port),
        None => Ok(SkillLoadOutcome {
            skills: Vec::new(),
            diagnostics: Vec::new(),
            total_discovered: 0,
        }),
    }
}

/// One skill, by its name or by its name with that of its plugin, with its text and the diagnostics
/// of all.
pub fn inspect_zcode_skill(
    name: &str,
    options: &ListZCodeSkillsOptions,
    host: &ZCodePluginsHost,
) -> Result<ZCodeSkillInspection, PortError> {
    let discovery = SkillDiscovery::new(options, host)?;
    let Some(skill_port) = &discovery.skill_port else {
        return Err(PortError::failed("Skills are disabled.".to_string()));
    };
    let outcome = discovery.discover(skill_port)?;
    let mut skills = outcome.skills.iter();
    if !skills.any(|skill| skill.name == name || skill.qualified_name.as_deref() == Some(name)) {
        return Err(PortError::failed(format!("Skill not found: {name}")));
    }
    let request = SkillLoadRequest {
        name: name.to_string(),
        working_directory: discovery.working_directory.clone(),
        roots: None,
        max_bytes: None,
        trace: None,
    };
    let options = SkillOperationOptions::default();
    Ok(ZCodeSkillInspection {
        skill: skill_port.load_skill(&request, &options, &CancelToken::new())?,
        diagnostics: outcome.diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
    use zc_shared::project_names::PROJECT_DIR_NAME;

    use super::*;
    use crate::app::bundled_plugins::tests::Warnings;
    use crate::app::official_plugin_cache_fs::probe::scratch;
    use crate::plugins::tests::{plugins_host, write_files};

    fn options_of(row: &Value, root: &str, logger: Arc<Warnings>) -> ListZCodeSkillsOptions {
        let given = row["options"].to_string().replace("SCRATCH", root);
        let given: Value = serde_json::from_str(&given).expect("options");
        // A member that is null in the record is left out; one that is missing has the default.
        let text = |key: &str, default: Option<String>| match given.get(key) {
            Some(value) => value.as_str().map(str::to_string),
            None => default,
        };
        ListZCodeSkillsOptions {
            env: Some(EnvRecord::new()),
            include_visualize: given.get("includeVisualize") == Some(&json!(true)),
            logger: Some(logger),
            project_config_path: text("projectConfigPath", None),
            skip_user_config: given.get("skipUserConfig") == Some(&json!(true)),
            user_config_path: Some(format!("{root}/user/config.json")),
            working_directory: text("workingDirectory", Some(format!("{root}/work"))),
        }
    }

    fn masked(value: &Value, place: &str) -> Value {
        serde_json::from_str(&value.to_string().replace(place, "SCRATCH")).expect("a value")
    }

    /// The rows `skills` of skills_probe.out.
    #[test]
    fn skills_are_found_and_loaded_as_in_the_original() {
        let record = include_str!("../../../lanes/t23/skills_probe.out");
        let rows = record.lines();
        let rows = rows.filter(|line| line.starts_with("{\"kind\":\"skills\""));
        let scratch = scratch("skills");
        let mut count = 0;
        for line in rows {
            let row = line
                .replace("PROJECTDIR", PROJECT_DIR_NAME)
                .replace("DATAROOT", ZCODE_DATA_ROOT_DIR_NAME);
            let row: Value = serde_json::from_str(&row).expect("a JSON row");
            let root = scratch.join(row["case"].as_str().expect("a name"));
            write_files(&root, &row["files"]);
            let place = root.display().to_string();
            let warnings = Arc::new(Warnings::default());
            let options = options_of(&row, &place, warnings.clone());
            let host = plugins_host(&place);
            for (index, step) in row["steps"].as_array().expect("steps").iter().enumerate() {
                count += 1;
                let input = step["input"].as_str().unwrap_or_default();
                let result = match step["op"].as_str().expect("an operation") {
                    "list" => list_zcode_skills(&options, &host).map(|value| json!(value)),
                    "inspect" => {
                        inspect_zcode_skill(input, &options, &host).map(|value| json!(value))
                    }
                    other => panic!("no operation {other}"),
                };
                let (value, error) = match result {
                    Ok(value) => (value, Value::Null),
                    Err(error) => (Value::Null, json!(error.message())),
                };
                for (part, own) in [("value", value), ("error", error)] {
                    let own = masked(&own, &place);
                    assert_eq!(own, step[part], "{} step {index}: {part}", row["case"]);
                }
            }
            let logs = warnings.0.lock().expect("the warnings");
            let logs: Vec<Value> = logs
                .iter()
                .map(|log| json!(["warn", log[0], log[1]]))
                .collect();
            assert_eq!(masked(&json!(logs), &place), row["logs"], "{}", row["case"]);
        }
        assert_eq!(count, 50);
    }
}
