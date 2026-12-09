//! Port of `apps/zcode-cli/packages/core/src/context/builder.ts`: system prompt assembly.
//!
//! The builder orders the sections (stable system, dynamic system, stable meta user, dynamic
//! meta user) and assembles up to three system messages (CLI prefix, stable body, dynamic body)
//! and the meta user bodies (skill listing, context prefix). An OpenAI-compatible adapter joins
//! the leading system messages with no separator; every later block brings its own left margin.

use std::sync::Arc;

use zc_contracts::model::index::{
    ModelCacheControl, ModelCacheControlType, ModelInputMessage, ModelMessageContent,
    ModelMessageRole,
};

use crate::context::dynamic_sections::{
    build_context_management_section, build_dynamic_behavior_section, build_output_style_section,
    build_session_guidance_section,
};
use crate::context::sections::cli_prefix::build_cli_prefix_section;
use crate::context::sections::current_date::build_current_date_section;
use crate::context::sections::desktop::build_desktop_context_section;
use crate::context::sections::env_info::{
    build_env_info_section, build_git_system_context_section,
};
use crate::context::sections::identity::build_identity_section;
use crate::context::sections::memory::build_memory_section;
use crate::context::sections::request_user_context::{
    RequestUserContextInput, build_request_user_context_section,
};
use crate::context::sections::skills::{SkillsSectionOptions, build_skills_section};
use crate::context::sections::workflow_actor::build_workflow_actor_identity_section;
use crate::context::types::{
    ContextBuildResult, ContextBuilderConfig, ContextCacheHint, ContextInjectionTarget,
    ContextMetaUserAttachment, ContextMetaUserAttachmentSource, ContextSection, ContextSource,
    EnvInfo, PresentationSurface,
};
use crate::memory::project_memory_retrieval_branch::ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH;
use crate::tool::registry::ToolRegistry;

const EPHEMERAL_CACHE_CONTROL: ModelCacheControl = ModelCacheControl {
    type_: ModelCacheControlType::Ephemeral,
    ttl: None,
    scope: None,
};
/// The registered name of the Skill tool (the same literal as the handler's metadata name).
const SKILL_TOOL_NAME: &str = "Skill";

/// Why a build failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextBuildError(pub String);

impl std::fmt::Display for ContextBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ContextBuildError {}

/// Assembles the system prompt from a config.
#[derive(Debug, Clone)]
pub struct ContextBuilder {
    config: ContextBuilderConfig,
    custom_sections: Vec<ContextSection>,
}

/// A custom section as `addSection` takes it: the counts are computed, the target defaults to
/// `system` and the hint to `dynamic`.
#[derive(Debug, Clone)]
pub struct CustomSectionInput {
    /// A readable name.
    pub name: String,
    /// Where it comes from.
    pub source: ContextSource,
    /// The content.
    pub content: String,
    /// Where it goes (default `system`).
    pub injection_target: Option<ContextInjectionTarget>,
    /// The cache hint (default `dynamic`).
    pub cache_hint: Option<ContextCacheHint>,
}

impl ContextBuilder {
    /// A builder over `config`.
    pub fn new(config: ContextBuilderConfig) -> Self {
        ContextBuilder {
            config,
            custom_sections: Vec::new(),
        }
    }

    /// `setToolRegistry`: kept as a compatible entry point. Tool descriptions travel in the model
    /// request's `tools` field and are no longer mirrored into the system prompt.
    pub fn set_tool_registry(&mut self, _registry: Arc<dyn ToolRegistry>) -> &mut Self {
        self
    }

    /// Replaces the environment facts.
    pub fn set_env_info(&mut self, env_info: EnvInfo) -> &mut Self {
        self.config.env_info = env_info;
        self
    }

    /// Adds a custom section (for later extensions).
    pub fn add_section(&mut self, section: CustomSectionInput) -> &mut Self {
        self.custom_sections.push(ContextSection::new(
            &section.name,
            section.source,
            section
                .injection_target
                .unwrap_or(ContextInjectionTarget::System),
            section.cache_hint.unwrap_or(ContextCacheHint::Dynamic),
            section.content,
        ));
        self
    }

    /// Builds the context.
    pub fn build(&self) -> Result<ContextBuildResult, ContextBuildError> {
        let config = &self.config;
        let mut sections: Vec<ContextSection> = Vec::new();
        let active_output_style = config
            .output_style
            .as_ref()
            .filter(|style| !style.prompt.trim().is_empty());
        let custom_system_prompt = config
            .custom_system_prompt
            .as_deref()
            .map(str::trim)
            .filter(|prompt| !prompt.is_empty());
        let has_custom_system_prompt = custom_system_prompt.is_some();
        // The workflow subagent identity is a third path; it excludes a custom system prompt
        // (both at once can only be a wiring mistake), so fail loudly instead of picking one.
        let workflow_actor = config.workflow_actor.as_ref();
        if workflow_actor.is_some() && has_custom_system_prompt {
            return Err(ContextBuildError(
                "ContextBuilder: workflowActor and customSystemPrompt are mutually exclusive"
                    .to_string(),
            ));
        }
        let is_workflow_actor = workflow_actor.is_some();

        // 1. CLI / product prefix, the short leading identity block (not for a workflow
        // subagent: it is the wrong identity there).
        if !is_workflow_actor {
            sections.push(build_cli_prefix_section());
        }

        // 2. Stable agent behaviour or the custom prompt body.
        if let Some(prompt) = custom_system_prompt {
            sections.push(ContextSection::new(
                "Custom System Prompt",
                ContextSource::CustomSystemPrompt,
                ContextInjectionTarget::System,
                ContextCacheHint::Stable,
                format!("\n{prompt}"),
            ));
        } else if let Some(actor) = workflow_actor {
            sections.push(build_workflow_actor_identity_section(actor));
        } else {
            sections.push(build_identity_section(active_output_style));
        }

        // 3. Dynamic system context. A custom prompt skips the default system prompt system
        // and the system context altogether; a workflow subagent skips the three sections that
        // talk to a user (desktop, dynamic behaviour, session guidance).
        if !has_custom_system_prompt {
            if !is_workflow_actor
                && config.presentation_surface == Some(PresentationSurface::ZcodeDesktop)
            {
                sections.push(build_desktop_context_section(
                    config.gen_ui_output_directory.as_deref(),
                ));
            }
            if !is_workflow_actor {
                sections.push(build_dynamic_behavior_section());
            }
            let session_guidance = if is_workflow_actor {
                None
            } else {
                build_session_guidance_section(
                    config.guidance_tool_names.as_deref().unwrap_or(&[]),
                    config
                        .skills
                        .as_ref()
                        .is_some_and(|skills| !skills.skills.is_empty()),
                )
            };
            if let Some(section) = session_guidance {
                sections.push(section);
            }
            if let Some(section) = build_memory_section(
                config.memory_root.as_deref(),
                ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH,
            ) {
                sections.push(section);
            }
            sections.push(build_env_info_section(
                &config.env_info,
                config.model.as_ref(),
                &config.additional_directories,
            ));
            if let Some(section) = build_output_style_section(active_output_style) {
                sections.push(section);
            }
            sections.push(build_context_management_section());
            if let Some(section) = build_git_system_context_section(&config.env_info) {
                sections.push(section);
            }
        }

        // 4. Skills as a meta user system reminder, matching the provider block layout; only
        // when the runtime has a Skill tool (an absent tool list keeps the old behaviour).
        if let Some(skills) = config
            .skills
            .as_ref()
            .filter(|_| self.skill_tool_available())
            && let Some(section) = build_skills_section(SkillsSectionOptions {
                outcome: skills,
                metadata_budget: config.skill_metadata_budget,
            })
        {
            sections.push(section);
        }

        // 5. Meta user context: workspace instructions and project memory first, the date second.
        if let Some(section) = build_request_user_context_section(RequestUserContextInput {
            user_instructions: config.user_instructions.as_ref(),
            memory_index_content: config.memory_index_content.as_deref(),
            memory_root: config.memory_root.as_deref(),
        }) {
            sections.push(section);
        }
        if let Some(section) = build_current_date_section(config.current_date.as_deref()) {
            sections.push(section);
        }

        // 6. Custom sections.
        sections.extend(self.custom_sections.iter().cloned());

        let ordered = order_sections_for_injection(sections);
        let total_chars = ordered.iter().map(|section| section.chars).sum();
        let total_tokens = ordered.iter().map(|section| section.tokens).sum();
        let system_messages = assemble_system_messages(&ordered);
        let meta_user_attachments = assemble_meta_user_attachments(&ordered);
        Ok(ContextBuildResult {
            sections: ordered,
            total_chars,
            total_tokens,
            system_messages,
            meta_user_attachments,
        })
    }

    fn skill_tool_available(&self) -> bool {
        match &self.config.guidance_tool_names {
            None => true,
            Some(names) => names.iter().any(|name| name == SKILL_TOOL_NAME),
        }
    }
}

fn system_message(content: String, cache_control: Option<ModelCacheControl>) -> ModelInputMessage {
    ModelInputMessage {
        role: ModelMessageRole::System,
        content: ModelMessageContent::Text(content),
        cache_control,
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }
}

fn assemble_system_messages(sections: &[ContextSection]) -> Vec<ModelInputMessage> {
    let mut messages = Vec::new();
    let system =
        |section: &&ContextSection| section.injection_target == ContextInjectionTarget::System;
    let cli_prefix = build_section_content(
        sections
            .iter()
            .filter(system)
            .filter(|section| section.source == ContextSource::CliPrefix),
    );
    if !cli_prefix.is_empty() {
        messages.push(system_message(cli_prefix, None));
    }
    let stable_body = build_section_content(sections.iter().filter(system).filter(|section| {
        section.cache_hint == ContextCacheHint::Stable && section.source != ContextSource::CliPrefix
    }));
    if !stable_body.is_empty() {
        messages.push(system_message(stable_body, Some(EPHEMERAL_CACHE_CONTROL)));
    }
    let dynamic_system = build_section_content(
        sections
            .iter()
            .filter(system)
            .filter(|section| section.cache_hint == ContextCacheHint::Dynamic),
    );
    if !dynamic_system.is_empty() {
        // By design the dynamic system block of the main agent brings its own left margin, the
        // same for every provider.
        messages.push(system_message(
            format!("\n\n{dynamic_system}"),
            Some(EPHEMERAL_CACHE_CONTROL),
        ));
    }
    messages
}

fn assemble_meta_user_attachments(sections: &[ContextSection]) -> Vec<ContextMetaUserAttachment> {
    let mut attachments = Vec::new();
    let meta: Vec<&ContextSection> = sections
        .iter()
        .filter(|section| section.injection_target == ContextInjectionTarget::MetaUser)
        .collect();
    let skills: Vec<ContextSection> = meta
        .iter()
        .filter(|section| section.source == ContextSource::Skills)
        .map(|section| (*section).clone())
        .collect();
    if let Some(content) = build_skills_meta_user_body(&skills) {
        attachments.push(ContextMetaUserAttachment {
            source: ContextMetaUserAttachmentSource::SkillsListing,
            content,
        });
    }
    let context: Vec<ContextSection> = meta
        .iter()
        .filter(|section| section.source != ContextSource::Skills)
        .map(|section| (*section).clone())
        .collect();
    if let Some(content) = build_context_meta_user_body(&context) {
        attachments.push(ContextMetaUserAttachment {
            source: ContextMetaUserAttachmentSource::ContextPrefix,
            content,
        });
    }
    attachments
}

fn order_sections_for_injection(sections: Vec<ContextSection>) -> Vec<ContextSection> {
    let mut ordered = Vec::with_capacity(sections.len());
    for (target, hint) in [
        (ContextInjectionTarget::System, ContextCacheHint::Stable),
        (ContextInjectionTarget::System, ContextCacheHint::Dynamic),
        (ContextInjectionTarget::MetaUser, ContextCacheHint::Stable),
        (ContextInjectionTarget::MetaUser, ContextCacheHint::Dynamic),
    ] {
        ordered.extend(
            sections
                .iter()
                .filter(|section| section.injection_target == target && section.cache_hint == hint)
                .cloned(),
        );
    }
    ordered
}

/// The context prefix body: the preamble, the sections, and the relevance note.
pub fn build_context_meta_user_body(sections: &[ContextSection]) -> Option<String> {
    if sections.is_empty() {
        return None;
    }
    Some(
        [
            "As you answer the user's questions, you can use the following context:".to_string(),
            build_section_content(sections.iter()),
            String::new(),
            "      IMPORTANT: this context may or may not be relevant to your tasks. You should not respond to this context unless it is highly relevant to your task.".to_string(),
        ]
        .join("\n"),
    )
}

/// The skill listing body; `None` when empty.
pub fn build_skills_meta_user_body(sections: &[ContextSection]) -> Option<String> {
    let content = build_section_content(sections.iter());
    (!content.is_empty()).then_some(content)
}

fn build_section_content<'a>(sections: impl Iterator<Item = &'a ContextSection>) -> String {
    sections
        .map(|section| section.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// `createContextBuilder(config)`.
pub fn create_context_builder(config: ContextBuilderConfig) -> ContextBuilder {
    ContextBuilder::new(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::types::ContextModel;
    use zc_contracts::model::index::model_message_content_to_text;

    /// The system message of the golden request in the reference tree beside the repository.
    /// A public clone has no reference tree: the test is then skipped with a note on stderr,
    /// except when `ZC_REF_REQUIRED` is set, where a missing tree fails it.
    fn golden_system() -> Option<String> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../ref/golden/req-001.json"
        );
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                assert!(
                    std::env::var_os("ZC_REF_REQUIRED").is_none(),
                    "ZC_REF_REQUIRED is set and the golden request is missing: {path}: {error}"
                );
                eprintln!("skipped: no reference tree ({path}: {error})");
                return None;
            }
        };
        let value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        Some(
            value["body"]["messages"][0]["content"]
                .as_str()
                .expect("the system message is text")
                .to_string(),
        )
    }

    /// The text between `before` and `after` in the golden system message: the paths of the
    /// machine that recorded it are read from the recording, never written here.
    fn golden_field(golden: &str, before: &str, after: &str) -> String {
        let start = golden
            .find(before)
            .expect("the field is in the golden prompt")
            + before.len();
        let length = golden[start..].find(after).expect("the field ends");
        golden[start..start + length].to_string()
    }

    fn env(cwd: &str) -> EnvInfo {
        EnvInfo {
            cwd: cwd.to_string(),
            platform: "linux".to_string(),
            shell: "zsh".to_string(),
            os_version: "linux 7.3.1-1-cachyos x64".to_string(),
            node_version: "v26".to_string(),
            is_git_repository: Some(false),
            git_branch: None,
            git_main_branch: None,
            git_user: None,
            git_status: None,
            git_status_lines: None,
            recent_commits: None,
        }
    }

    #[test]
    fn the_system_prompt_of_the_golden_request_is_rebuilt_byte_for_byte() {
        let Some(golden) = golden_system() else {
            return;
        };
        let cwd = golden_field(&golden, "- Primary working directory: ", "\n");
        let mut config = ContextBuilderConfig::new(cwd.clone(), env(&cwd));
        config.memory_root = Some(golden_field(
            &golden,
            "You have a persistent file-based memory at `",
            "/`.",
        ));
        config.model = Some(ContextModel {
            provider_id: "gpu-rack".to_string(),
            model_id: "mock-model".to_string(),
        });
        config.current_date = Some("2026-11-25".to_string());
        config.guidance_tool_names = Some(vec!["Skill".to_string(), "Read".to_string()]);
        config.skills = Some(zc_contracts::skills::index::SkillLoadOutcome {
            skills: Vec::new(),
            diagnostics: Vec::new(),
            total_discovered: 0,
        });
        let built = ContextBuilder::new(config.clone()).build().unwrap();
        assert_eq!(built.system_messages.len(), 3);
        let joined: String = built
            .system_messages
            .iter()
            .map(|message| model_message_content_to_text(&message.content))
            .collect();
        // The golden session had skills, so it carries the session guidance line.
        let without_guidance = golden.replace(
            "# Session-specific guidance\n- When the user types `/<skill-name>`, invoke it via Skill. Only use skills listed in the user-invocable skills section \u{2014} don't guess.\n\n",
            "",
        );
        assert_ne!(
            golden, without_guidance,
            "the golden prompt has the guidance"
        );
        assert_eq!(joined, without_guidance);
        assert_eq!(built.system_messages[0].cache_control, None);
        assert_eq!(
            built.system_messages[2].cache_control,
            Some(EPHEMERAL_CACHE_CONTROL)
        );
        // The date goes into the context prefix, as in the golden second user message.
        assert_eq!(
            built.meta_user_attachments,
            vec![ContextMetaUserAttachment {
                source: ContextMetaUserAttachmentSource::ContextPrefix,
                content: "As you answer the user's questions, you can use the following context:\n# currentDate\nToday's date is 2026-11-25.\n\n      IMPORTANT: this context may or may not be relevant to your tasks. You should not respond to this context unless it is highly relevant to your task.".to_string(),
            }]
        );
    }

    #[test]
    fn a_custom_prompt_replaces_the_body_and_excludes_a_workflow_actor() {
        let mut config = ContextBuilderConfig::new("/w", env("/w"));
        config.custom_system_prompt = Some("  Be a pirate.  ".to_string());
        let built = ContextBuilder::new(config.clone()).build().unwrap();
        let texts: Vec<String> = built
            .system_messages
            .iter()
            .map(|message| model_message_content_to_text(&message.content))
            .collect();
        assert_eq!(
            texts,
            [
                "You are ZCode, an interactive coding agent",
                "\nBe a pirate."
            ]
        );
        config.workflow_actor = Some(Default::default());
        assert_eq!(
            ContextBuilder::new(config).build().unwrap_err().to_string(),
            "ContextBuilder: workflowActor and customSystemPrompt are mutually exclusive"
        );
    }
}
