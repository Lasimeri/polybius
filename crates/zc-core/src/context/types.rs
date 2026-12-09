//! Port of `apps/zcode-cli/packages/core/src/context/types.ts`: the types of the context builder
//! (system prompt assembly).
//!
//! Differences: `ContextBuilderConfig.model` is the provider and model id of the step
//! ([`ContextModel`]) instead of a whole `Model` handle, because the builder reads only those two
//! ids. `agentProfiles` and `compact` are carried as the original carries them (no section of
//! the builder reads them); the constructor leaves both absent, as the original's optional
//! fields are.

use serde::{Deserialize, Serialize};
use zc_shared::subagent_profile::AgentProfile;

use crate::compact::policy::AutoCompactPolicyConfig;
use zc_contracts::interfaces::context_source_port::UserInstructionsOptions;
use zc_contracts::model::index::ModelInputMessage;

pub use zc_contracts::interfaces::context_source_port::{
    EnvInfo, PackageManager, ProjectContext, ProjectType, ResolvedUserInstructionSource,
    ResolvedUserInstructions,
};
use zc_contracts::skills::index::SkillLoadOutcome;

/// Where a section comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContextSource {
    /// CLI / product identity prefix.
    #[serde(rename = "cli_prefix")]
    CliPrefix,
    /// The agent's base description.
    #[serde(rename = "identity")]
    Identity,
    /// Environment facts (cwd, platform, git repository yes or no).
    #[serde(rename = "env_info")]
    EnvInfo,
    /// The git snapshot.
    #[serde(rename = "system_context")]
    SystemContext,
    /// The available skills.
    #[serde(rename = "skills")]
    Skills,
    /// Tool definitions.
    #[serde(rename = "tools")]
    Tools,
    /// The provider-visible request-level user context block.
    #[serde(rename = "request_user_context")]
    RequestUserContext,
    /// The long-term memory read path.
    #[serde(rename = "memory")]
    Memory,
    /// Today's date.
    #[serde(rename = "current_date")]
    CurrentDate,
    /// A custom stable system body.
    #[serde(rename = "custom_system_prompt")]
    CustomSystemPrompt,
    /// The identity of a dynamic workflow subagent: contract plus persona.
    #[serde(rename = "workflow_actor_identity")]
    WorkflowActorIdentity,
    /// A subagent's own identity and task prompt.
    #[serde(rename = "subagent_agent_prompt")]
    SubagentAgentPrompt,
    /// General operating notes for subagents.
    #[serde(rename = "subagent_notes")]
    SubagentNotes,
    /// A subagent's environment and model context.
    #[serde(rename = "subagent_environment")]
    SubagentEnvironment,
    /// Dynamic behaviour boundaries.
    #[serde(rename = "dynamic_behavior")]
    DynamicBehavior,
    /// Guidance for the built-in capabilities available now.
    #[serde(rename = "session_guidance")]
    SessionGuidance,
    /// The output style.
    #[serde(rename = "output_style")]
    OutputStyle,
    /// Long-context management notes.
    #[serde(rename = "context_management")]
    ContextManagement,
    /// The rendering and interaction protocol of ZCode Desktop.
    #[serde(rename = "desktop_context")]
    DesktopContext,
}

/// Where a section is injected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContextInjectionTarget {
    /// A system message.
    #[serde(rename = "system")]
    System,
    /// A meta user message (a `<system-reminder>` before the conversation).
    #[serde(rename = "meta_user")]
    MetaUser,
}

/// How stable a section is, as a cache hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContextCacheHint {
    /// Stable across requests.
    #[serde(rename = "stable")]
    Stable,
    /// May change between requests.
    #[serde(rename = "dynamic")]
    Dynamic,
}

/// Where the conversation is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PresentationSurface {
    /// A terminal.
    #[serde(rename = "terminal")]
    Terminal,
    /// The ZCode desktop application.
    #[serde(rename = "zcode_desktop")]
    ZcodeDesktop,
}

/// One section of the context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSection {
    /// A readable name.
    pub name: String,
    /// Where it comes from.
    pub source: ContextSource,
    /// Where it is injected.
    pub injection_target: ContextInjectionTarget,
    /// How stable it is.
    pub cache_hint: ContextCacheHint,
    /// Characters (JavaScript length).
    pub chars: u64,
    /// Estimated tokens.
    pub tokens: u64,
    /// The whole content.
    pub content: String,
    /// The first 100 characters.
    pub preview: String,
}

impl ContextSection {
    /// A section with its counts and preview computed from `content` (the object literal every
    /// section builder of the TypeScript writes: `chars: content.length`,
    /// `tokens: estimateTokens(content)`, `preview: content.slice(0, 100)`).
    pub fn new(
        name: &str,
        source: ContextSource,
        injection_target: ContextInjectionTarget,
        cache_hint: ContextCacheHint,
        content: String,
    ) -> ContextSection {
        ContextSection {
            name: name.to_string(),
            source,
            injection_target,
            cache_hint,
            chars: zc_json::utf16::len(&content) as u64,
            tokens: crate::context::utils::estimate_tokens(&content),
            preview: zc_json::utf16::slice(&content, 0, 100),
            content,
        }
    }
}

/// What a meta user attachment carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContextMetaUserAttachmentSource {
    /// The skill listing.
    #[serde(rename = "skills_listing")]
    SkillsListing,
    /// The context prefix (instructions, memory index, date).
    #[serde(rename = "context_prefix")]
    ContextPrefix,
}

/// A meta user body, not yet wrapped in `<system-reminder>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextMetaUserAttachment {
    /// What it carries.
    pub source: ContextMetaUserAttachmentSource,
    /// The body.
    pub content: String,
}

/// What the builder produces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextBuildResult {
    /// The sections in injection order.
    pub sections: Vec<ContextSection>,
    /// Characters of all sections.
    pub total_chars: u64,
    /// Estimated tokens of all sections.
    pub total_tokens: u64,
    /// The system messages (the builder only assembles system messages).
    pub system_messages: Vec<ModelInputMessage>,
    /// Meta user bodies, not wrapped in `<system-reminder>`.
    pub meta_user_attachments: Vec<ContextMetaUserAttachment>,
}

/// An output style that replaces the interactive identity line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputStylePromptConfig {
    /// The style's name.
    pub name: String,
    /// The style's prompt.
    pub prompt: String,
    /// Keeps the coding instructions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_coding_instructions: Option<bool>,
}

/// The provider and model of the step being prompted (the part of `Model` the builder reads).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextModel {
    /// The provider id.
    pub provider_id: String,
    /// The model id.
    pub model_id: String,
}

/// What the builder is configured with.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextBuilderConfig {
    /// The working directory.
    pub working_directory: String,
    /// Extra directories resolved for this run.
    pub additional_directories: Vec<String>,
    /// The environment facts.
    pub env_info: EnvInfo,
    /// The model of the current step; not a context source and not persisted.
    pub model: Option<ContextModel>,
    /// Where the conversation is shown.
    pub presentation_surface: Option<PresentationSurface>,
    /// The Gen UI output directory of a desktop session.
    pub gen_ui_output_directory: Option<String>,
    /// Today's date (`YYYY-MM-DD`).
    pub current_date: Option<String>,
    /// The user's instruction files.
    pub user_instructions: Option<ResolvedUserInstructions>,
    /// The project kind.
    pub project_context: Option<ProjectContext>,
    /// The memory directory.
    pub memory_root: Option<String>,
    /// The text of the memory index.
    pub memory_index_content: Option<String>,
    /// The discovered skills.
    pub skills: Option<SkillLoadOutcome>,
    /// The subagent profiles of the runtime config (`config.subagents?.profiles`).
    pub agent_profiles: Option<Vec<AgentProfile>>,
    /// Embedded search is on.
    pub embedded_search_enabled: Option<bool>,
    /// Characters the skill listing may take.
    pub skill_metadata_budget: Option<usize>,
    /// A custom system prompt that replaces the default body.
    pub custom_system_prompt: Option<String>,
    /// The identity input of a dynamic workflow subagent (mutually exclusive with
    /// `custom_system_prompt`).
    pub workflow_actor: Option<WorkflowActorContext>,
    /// The language.
    pub language: Option<String>,
    /// The output style.
    pub output_style: Option<OutputStylePromptConfig>,
    /// The automatic compaction policy.
    pub compact: Option<AutoCompactPolicyConfig>,
    /// The tool names of the runtime right now (`None`: not known).
    pub guidance_tool_names: Option<Vec<String>>,
}

impl ContextBuilderConfig {
    /// A config with these two required fields and every optional one absent.
    pub fn new(working_directory: impl Into<String>, env_info: EnvInfo) -> Self {
        ContextBuilderConfig {
            working_directory: working_directory.into(),
            additional_directories: Vec::new(),
            env_info,
            model: None,
            presentation_surface: None,
            gen_ui_output_directory: None,
            current_date: None,
            user_instructions: None,
            project_context: None,
            memory_root: None,
            memory_index_content: None,
            skills: None,
            agent_profiles: None,
            embedded_search_enabled: None,
            skill_metadata_budget: None,
            custom_system_prompt: None,
            workflow_actor: None,
            language: None,
            output_style: None,
            compact: None,
            guidance_tool_names: None,
        }
    }
}

/// The identity input of a workflow subagent: its effective name (absent when anonymous) and the
/// persona system prompt its author wrote (may be absent). There are no tool tiers: every
/// subagent has the full working tool set, and the contract is one text.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkflowActorContext {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The persona.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
}

/// `ContextUserInstructionsRequest`.
pub type ContextUserInstructionsRequest = UserInstructionsOptions;
