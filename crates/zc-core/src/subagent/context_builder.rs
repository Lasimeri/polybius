//! Port of `apps/zcode-cli/packages/core/src/subagent/context-builder.ts`: a subagent's system
//! prompt and meta user context.
//!
//! The child's request starts with two system messages: the CLI prefix, then the agent prompt,
//! the common notes and the environment block in one message (one cache mark for the group, so
//! that the breakpoints are not used up by marking every section; each section keeps its own
//! left margin). The meta user bodies follow: the skill listing, then the context prefix (the
//! user instructions and the current date). The main agent's identity, dynamic sections and
//! git context are not part of it.
//!
//! Difference: the original class extends the main `ContextBuilder` and overrides `build` and
//! `setEnvInfo`; the port is its own struct with those two methods and
//! [`SubagentContextBuilder::base_config`] (the configuration the original hands its base
//! class).

use zc_contracts::model::index::{
    ModelCacheControl, ModelCacheControlType, ModelInputMessage, ModelMessageContent,
    ModelMessageRole,
};
use zc_contracts::skills::index::SkillLoadOutcome;

use crate::context::builder::{build_context_meta_user_body, build_skills_meta_user_body};
use crate::context::sections::cli_prefix::build_cli_prefix_section;
use crate::context::sections::current_date::build_current_date_section;
use crate::context::sections::request_user_context::{
    RequestUserContextInput, build_request_user_context_section,
};
use crate::context::sections::skills::{SkillsSectionOptions, build_skills_section};
use crate::context::types::{
    ContextBuildResult, ContextBuilderConfig, ContextCacheHint, ContextInjectionTarget,
    ContextMetaUserAttachment, ContextMetaUserAttachmentSource, ContextModel, ContextSection,
    ContextSource, EnvInfo, ResolvedUserInstructions,
};
use crate::subagent::system_prompt::{
    SubagentEnvironmentContextOptions, build_subagent_common_notes,
    build_subagent_environment_context,
};

/// `SubagentContextBuilderConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentContextBuilderConfig {
    /// The profile's prompt (general-purpose's, Explore's, a Markdown profile's body).
    pub agent_prompt: String,
    /// Today's date (`YYYY-MM-DD`).
    pub current_date: Option<String>,
    /// The environment facts.
    pub env_info: EnvInfo,
    /// The child's model.
    pub model: Option<ContextModel>,
    /// Characters the skill listing may take.
    pub skill_metadata_budget: Option<usize>,
    /// The skills found for the session.
    pub skills: Option<SkillLoadOutcome>,
    /// The instruction files (only for profiles that inject them).
    pub user_instructions: Option<ResolvedUserInstructions>,
}

const EPHEMERAL_CACHE_CONTROL: ModelCacheControl = ModelCacheControl {
    type_: ModelCacheControlType::Ephemeral,
    ttl: None,
    scope: None,
};

/// `SubagentContextBuilder`.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentContextBuilder {
    subagent_config: SubagentContextBuilderConfig,
}

impl SubagentContextBuilder {
    /// A builder over `config`.
    pub fn new(config: SubagentContextBuilderConfig) -> SubagentContextBuilder {
        SubagentContextBuilder {
            subagent_config: config,
        }
    }

    /// `setEnvInfo`: replaces the environment facts.
    pub fn set_env_info(&mut self, env_info: EnvInfo) -> &mut Self {
        self.subagent_config.env_info = env_info;
        self
    }

    /// `toBaseContextBuilderConfig`: what the original hands its base class.
    pub fn base_config(&self) -> ContextBuilderConfig {
        let config = &self.subagent_config;
        let mut base =
            ContextBuilderConfig::new(config.env_info.cwd.clone(), config.env_info.clone());
        base.model = config.model.clone();
        base.current_date = config.current_date.clone();
        base.skill_metadata_budget = config.skill_metadata_budget;
        base.skills = config.skills.clone();
        base
    }

    /// `build`: the sections in order (system, then meta user), the two system messages and the
    /// meta user bodies.
    pub fn build(&self) -> ContextBuildResult {
        let sections = build_subagent_context_sections(&self.subagent_config);
        let ordered = order_subagent_sections(sections);
        let total_chars = ordered.iter().map(|section| section.chars).sum();
        let total_tokens = ordered.iter().map(|section| section.tokens).sum();
        let system: Vec<&ContextSection> = ordered
            .iter()
            .filter(|section| section.injection_target == ContextInjectionTarget::System)
            .collect();
        let prefix: Vec<&ContextSection> = system
            .iter()
            .copied()
            .filter(|section| section.source == ContextSource::CliPrefix)
            .collect();
        let rest: Vec<&ContextSection> = system
            .iter()
            .copied()
            .filter(|section| section.source != ContextSource::CliPrefix)
            .collect();
        let system_messages = [prefix, rest]
            .into_iter()
            .filter(|group| !group.is_empty())
            .map(|group| ModelInputMessage {
                role: ModelMessageRole::System,
                content: ModelMessageContent::Text(
                    group
                        .iter()
                        .map(|section| section.content.as_str())
                        .collect(),
                ),
                cache_control: Some(EPHEMERAL_CACHE_CONTROL),
                tool_calls: None,
                tool_call_id: None,
                tool_name: None,
                is_error: None,
                provider_id: None,
                model_id: None,
            })
            .collect();
        let meta = |skills: bool| -> Vec<ContextSection> {
            ordered
                .iter()
                .filter(|section| {
                    section.injection_target == ContextInjectionTarget::MetaUser
                        && (section.source == ContextSource::Skills) == skills
                })
                .cloned()
                .collect()
        };
        let skills_content = build_skills_meta_user_body(&meta(true));
        let context_content = build_context_meta_user_body(&meta(false));
        let mut meta_user_attachments = Vec::new();
        if let Some(content) = skills_content {
            meta_user_attachments.push(ContextMetaUserAttachment {
                source: ContextMetaUserAttachmentSource::SkillsListing,
                content,
            });
        }
        if let Some(content) = context_content {
            meta_user_attachments.push(ContextMetaUserAttachment {
                source: ContextMetaUserAttachmentSource::ContextPrefix,
                content,
            });
        }
        ContextBuildResult {
            sections: ordered,
            total_chars,
            total_tokens,
            system_messages,
            meta_user_attachments,
        }
    }
}

/// `createSubagentContextBuilder`.
pub fn create_subagent_context_builder(
    config: SubagentContextBuilderConfig,
) -> SubagentContextBuilder {
    SubagentContextBuilder::new(config)
}

fn build_subagent_context_sections(config: &SubagentContextBuilderConfig) -> Vec<ContextSection> {
    let mut sections = vec![build_cli_prefix_section()];
    let agent_prompt = config
        .agent_prompt
        .trim_end_matches(zc_json::number::is_js_whitespace);
    if !agent_prompt.is_empty() {
        // An empty prompt is no section: its left margin alone must not become a system block.
        // By ZCode's design the agent prompt brings a single newline as its margin to the CLI
        // prefix; every later subagent system block brings two.
        sections.push(create_subagent_section(
            "Subagent Agent Prompt",
            ContextSource::SubagentAgentPrompt,
            ContextCacheHint::Stable,
            format!("\n{agent_prompt}"),
        ));
    }
    sections.push(create_subagent_section(
        "Subagent Notes",
        ContextSource::SubagentNotes,
        ContextCacheHint::Stable,
        format!("\n\n{}", build_subagent_common_notes()),
    ));
    sections.push(create_subagent_section(
        "Subagent Environment",
        ContextSource::SubagentEnvironment,
        ContextCacheHint::Dynamic,
        format!(
            "\n\n{}",
            build_subagent_environment_context(SubagentEnvironmentContextOptions {
                agent_prompt: &config.agent_prompt,
                env_info: &config.env_info,
                model: config.model.as_ref(),
            })
        ),
    ));
    if let Some(section) = build_request_user_context_section(RequestUserContextInput {
        user_instructions: config.user_instructions.as_ref(),
        ..RequestUserContextInput::default()
    }) {
        sections.push(section);
    }
    if let Some(section) = build_current_date_section(config.current_date.as_deref()) {
        sections.push(section);
    }
    if let Some(skills) = &config.skills
        && let Some(section) = build_skills_section(SkillsSectionOptions {
            outcome: skills,
            metadata_budget: config.skill_metadata_budget,
        })
    {
        sections.push(section);
    }
    sections
}

fn order_subagent_sections(sections: Vec<ContextSection>) -> Vec<ContextSection> {
    let (system, meta): (Vec<ContextSection>, Vec<ContextSection>) = sections
        .into_iter()
        .partition(|section| section.injection_target == ContextInjectionTarget::System);
    system.into_iter().chain(meta).collect()
}

fn create_subagent_section(
    name: &str,
    source: ContextSource,
    cache_hint: ContextCacheHint,
    content: String,
) -> ContextSection {
    ContextSection::new(
        name,
        source,
        ContextInjectionTarget::System,
        cache_hint,
        content,
    )
}

/// The texts lanes/t3/agent_texts_probe.ts took from the original (lanes/t3/agent_texts.json),
/// for the tests of the subagent and Agent tool files.
#[cfg(test)]
pub(crate) fn agent_texts_fixture() -> serde_json::Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../lanes/t3/agent_texts.json"
    );
    let text = std::fs::read_to_string(path).expect("the probe's texts are in the tree");
    serde_json::from_str(&text).expect("the probe wrote JSON")
}

/// The environment facts and instructions of the probe.
#[cfg(test)]
pub(crate) fn probe_env_info(is_git_repository: bool) -> EnvInfo {
    serde_json::from_value(serde_json::json!({
        "cwd": "/work/project",
        "platform": "linux",
        "shell": "zsh",
        "osVersion": "Linux 6.0.0",
        "nodeVersion": "v0",
        "isGitRepository": is_git_repository,
    }))
    .expect("environment facts")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::subagent::explore::{ExploreAgentPromptOptions, build_explore_agent_prompt};
    use crate::subagent::general_purpose::build_general_purpose_system_prompt;

    fn instructions() -> ResolvedUserInstructions {
        let source = json!({
            "filePath": "/home/user/CLAUDE.md", "fileName": "CLAUDE.md", "content": "Be brief.\n",
            "bytesRead": 10, "sizeBytes": 10, "truncated": false,
        });
        let mut whole = source.clone();
        whole["sources"] = json!([{ "scope": "user" }]);
        for (key, value) in source.as_object().expect("an object") {
            whole["sources"][0][key] = value.clone();
        }
        serde_json::from_value(whole).expect("instructions")
    }

    fn model() -> ContextModel {
        ContextModel {
            provider_id: "polybius".to_string(),
            model_id: "test-model".to_string(),
        }
    }

    /// The built context as the probe prints it.
    fn printed(built: &ContextBuildResult) -> Value {
        let system: Vec<Value> = built
            .system_messages
            .iter()
            .map(|message| match &message.content {
                zc_contracts::model::index::ModelMessageContent::Text(text) => json!(text),
                other => json!(format!("{other:?}")),
            })
            .collect();
        let meta: Vec<Value> = built
            .meta_user_attachments
            .iter()
            .map(|attachment| {
                json!([
                    serde_json::to_value(attachment.source).expect("a source"),
                    attachment.content
                ])
            })
            .collect();
        let sections: Vec<Value> = built
            .sections
            .iter()
            .map(|section| {
                json!([
                    serde_json::to_value(section.source).expect("a source"),
                    section.chars,
                    section.tokens
                ])
            })
            .collect();
        json!({ "system": system, "meta": meta, "sections": sections })
    }

    fn config(agent_prompt: String) -> SubagentContextBuilderConfig {
        SubagentContextBuilderConfig {
            agent_prompt,
            current_date: None,
            env_info: probe_env_info(true),
            model: None,
            skill_metadata_budget: None,
            skills: None,
            user_instructions: None,
        }
    }

    #[test]
    fn a_childs_context_is_the_originals() {
        let texts = agent_texts_fixture();
        let general = SubagentContextBuilderConfig {
            current_date: Some("2026-12-01".to_string()),
            model: Some(model()),
            user_instructions: Some(instructions()),
            ..config(build_general_purpose_system_prompt())
        };
        assert_eq!(
            printed(&create_subagent_context_builder(general).build()),
            texts["childGeneralPurpose"]
        );
        let explore = config(build_explore_agent_prompt(
            ExploreAgentPromptOptions::default(),
        ));
        assert_eq!(
            printed(&create_subagent_context_builder(explore).build()),
            texts["childExplore"]
        );
        let empty = SubagentContextBuilderConfig {
            current_date: Some("2026-12-01".to_string()),
            ..config("  \n".to_string())
        };
        assert_eq!(
            printed(&create_subagent_context_builder(empty).build()),
            texts["childEmptyPrompt"]
        );
    }

    #[test]
    fn the_prompts_and_notes_are_the_originals() {
        use crate::subagent::system_prompt::{
            SubagentEnvironmentContextOptions, build_subagent_common_notes,
            build_subagent_environment_context,
        };
        let texts = agent_texts_fixture();
        assert_eq!(
            texts["generalPurpose"].as_str(),
            Some(build_general_purpose_system_prompt().as_str())
        );
        assert_eq!(
            texts["explore"].as_str(),
            Some(build_explore_agent_prompt(ExploreAgentPromptOptions::default()).as_str())
        );
        let embedded = ExploreAgentPromptOptions {
            embedded_search_enabled: Some(true),
        };
        assert_eq!(
            texts["exploreEmbedded"].as_str(),
            Some(build_explore_agent_prompt(embedded).as_str())
        );
        assert_eq!(
            texts["notes"].as_str(),
            Some(build_subagent_common_notes().as_str())
        );
        let with_model = probe_env_info(true);
        let model = model();
        assert_eq!(
            texts["environment"].as_str(),
            Some(
                build_subagent_environment_context(SubagentEnvironmentContextOptions {
                    agent_prompt: "x",
                    env_info: &with_model,
                    model: Some(&model),
                })
                .as_str()
            )
        );
        let without = probe_env_info(false);
        assert_eq!(
            texts["environmentNoModel"].as_str(),
            Some(
                build_subagent_environment_context(SubagentEnvironmentContextOptions {
                    agent_prompt: "x",
                    env_info: &without,
                    model: None,
                })
                .as_str()
            )
        );
    }
}
