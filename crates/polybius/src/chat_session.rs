//! `chat_session`: what a conversation of the chat screen holds for its tools and its system
//! prompt: the session id, the working directory, the file-system port, the read-file state, and
//! the environment facts and request prefix built by the ported context builder
//! (`zc_core::context::builder`).
//!
//! The request prefix is what ZCodium sends before the conversation: the system message (CLI
//! prefix, identity, dynamic sections, environment, context management) and the `context_prefix`
//! meta user message wrapped in `<system-reminder>` (the instruction file of the home directory
//! under `# agentsMd`, then `# currentDate`). There is no memory directory and no skill listing in
//! the port yet, so those sections are absent.

use std::path::Path;
use std::sync::{Arc, Mutex};

use zc_adapters::fs::index::{NodeFileSystemAdapter, NodeFileSystemAdapterOptions};
use zc_aisdk::prompt::{Content, ModelMessage, UserContentPart};
use zc_aisdk::types::TextPart;
use zc_contracts::interfaces::context_source_port::{
    ResolvedUserInstructionSource, ResolvedUserInstructions, UserInstructionSourceScope,
};
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::model::index::model_message_content_to_text;
use zc_core::context::builder::ContextBuilder;
use zc_core::context::types::{
    ContextBuilderConfig, ContextMetaUserAttachmentSource, ContextModel, EnvInfo,
};
use zc_core::tool::types::ReadFileStateMap;

/// The provider id the screen's endpoint is known by (the provider options key of the request
/// and the `<provider>/<model>` name in the environment block).
pub const PROVIDER_ID: &str = "polybius";

/// The session state the tools share.
#[derive(Clone)]
pub struct ChatSession {
    /// The session id.
    pub session_id: String,
    /// The working directory (absolute).
    pub working_directory: String,
    /// The workspace root (absolute).
    pub workspace_root: String,
    /// Reads and writes files.
    pub file_system: Arc<dyn FileSystemPort>,
    /// What the tools have read in this session.
    pub read_file_state: Arc<Mutex<ReadFileStateMap>>,
}

impl ChatSession {
    /// A session rooted at `working_directory` with the local file system.
    pub fn new(working_directory: &str) -> ChatSession {
        ChatSession {
            session_id: format!("sess_{}", zc_libs::ids::uuid_v4()),
            working_directory: working_directory.to_string(),
            workspace_root: working_directory.to_string(),
            file_system: Arc::new(NodeFileSystemAdapter::new(
                NodeFileSystemAdapterOptions::default(),
            )),
            read_file_state: Arc::new(Mutex::new(ReadFileStateMap::new())),
        }
    }

    /// Forgets what the tools have read (a cleared conversation starts a new session state).
    pub fn reset(&mut self) {
        self.session_id = format!("sess_{}", zc_libs::ids::uuid_v4());
        self.read_file_state = Arc::new(Mutex::new(ReadFileStateMap::new()));
    }
}

/// The environment facts of `working_directory` on this machine.
pub fn env_info(working_directory: &str) -> EnvInfo {
    let git_dir = Path::new(working_directory)
        .ancestors()
        .map(|dir| dir.join(".git"))
        .find(|dir| dir.exists());
    let git_branch = git_dir.as_ref().and_then(|dir| {
        std::fs::read_to_string(dir.join("HEAD"))
            .ok()
            .and_then(|head| {
                head.trim()
                    .strip_prefix("ref: refs/heads/")
                    .map(str::to_string)
            })
    });
    let shell = std::env::var("SHELL")
        .ok()
        .and_then(|shell| shell.rsplit('/').next().map(str::to_string))
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| "sh".to_string());
    let release = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|release| release.trim().to_string())
        .unwrap_or_default();
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    EnvInfo {
        cwd: working_directory.to_string(),
        platform: std::env::consts::OS.to_string(),
        shell,
        os_version: format!("{} {release} {arch}", std::env::consts::OS),
        node_version: String::new(),
        is_git_repository: Some(git_dir.is_some()),
        git_branch,
        git_main_branch: None,
        git_user: None,
        git_status: None,
        git_status_lines: None,
        recent_commits: None,
    }
}

/// The instruction file of the screen as ZCodium's resolved user instructions (scope `user`:
/// it lives in the home directory).
pub fn home_instructions(path: &Path, text: &str) -> ResolvedUserInstructions {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string();
    let file_path = path.display().to_string();
    let size = text.len() as i64;
    ResolvedUserInstructions {
        file_path: file_path.clone(),
        file_name: file_name.clone(),
        content: text.to_string(),
        bytes_read: size,
        size_bytes: size,
        truncated: false,
        sources: Some(vec![ResolvedUserInstructionSource {
            scope: UserInstructionSourceScope::User,
            file_path,
            file_name,
            content: text.to_string(),
            bytes_read: size,
            size_bytes: size,
            truncated: false,
        }]),
    }
}

/// What the request prefix is built from.
pub struct PrefixInput<'a> {
    /// The environment facts.
    pub env_info: &'a EnvInfo,
    /// The model of the request.
    pub model: &'a str,
    /// Today's date (`YYYY-MM-DD`).
    pub current_date: &'a str,
    /// The instruction file (home `CLAUDE.md` or `AGENTS.md`).
    pub instructions: Option<ResolvedUserInstructions>,
    /// A system prompt given on the command line or with `/system <text>`: ZCodium's custom
    /// system prompt, which replaces the default body.
    pub custom_system_prompt: Option<&'a str>,
    /// The tool names of the session.
    pub tool_names: Vec<String>,
}

/// The messages before the conversation: one system message (the leading system blocks joined
/// as the OpenAI-compatible adapter joins them, with no separator) and the context prefix.
pub fn request_prefix(input: PrefixInput<'_>) -> Vec<ModelMessage> {
    let mut config = ContextBuilderConfig::new(input.env_info.cwd.clone(), input.env_info.clone());
    config.model = Some(ContextModel {
        provider_id: PROVIDER_ID.to_string(),
        model_id: input.model.to_string(),
    });
    config.current_date = Some(input.current_date.to_string());
    config.user_instructions = input.instructions;
    config.custom_system_prompt = input.custom_system_prompt.map(str::to_string);
    config.guidance_tool_names = Some(input.tool_names);
    let Ok(built) = ContextBuilder::new(config).build() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let system: String = built
        .system_messages
        .iter()
        .map(|message| model_message_content_to_text(&message.content))
        .collect();
    if !system.is_empty() {
        out.push(ModelMessage::System {
            content: system,
            provider_options: None,
        });
    }
    for attachment in built.meta_user_attachments {
        // Only the context prefix keeps a trailing newline after its closing tag.
        let trailing = if attachment.source == ContextMetaUserAttachmentSource::ContextPrefix {
            "\n"
        } else {
            ""
        };
        out.push(ModelMessage::User {
            content: Content::Text(format!(
                "<system-reminder>\n{}\n</system-reminder>{trailing}",
                attachment.content
            )),
            provider_options: None,
        });
    }
    out
}

/// A user message with plain text (as the request carries the user's prompt).
pub fn user_message(text: &str) -> ModelMessage {
    ModelMessage::User {
        content: Content::Parts(vec![UserContentPart::Text(TextPart {
            text: text.to_string(),
            provider_options: None,
        })]),
        provider_options: None,
    }
}

/// Today's local date as `YYYY-MM-DD`.
pub fn current_date() -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as i64)
        .unwrap_or(0);
    let offset_s = i64::from(zc_libs::tz::Tz::local().offset_at(now_ms));
    let local_ms = now_ms + offset_s * 1000;
    zc_json::date::to_iso(local_ms)[..10].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> EnvInfo {
        EnvInfo {
            cwd: "/w".to_string(),
            platform: "linux".to_string(),
            shell: "zsh".to_string(),
            os_version: "linux 7 x64".to_string(),
            node_version: String::new(),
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
    fn the_prefix_is_one_system_message_and_the_context_reminder() {
        let prefix = request_prefix(PrefixInput {
            env_info: &env(),
            model: "m",
            current_date: "2026-11-26",
            instructions: Some(home_instructions(Path::new("/h/CLAUDE.md"), "be terse")),
            custom_system_prompt: None,
            tool_names: vec!["Read".to_string()],
        });
        assert_eq!(prefix.len(), 2);
        let ModelMessage::System { content, .. } = &prefix[0] else {
            panic!("the first message is the system message");
        };
        assert!(content.starts_with(
            "You are ZCode, an interactive coding agent\nYou are an interactive ZCode agent"
        ));
        assert!(content.contains("- You are powered by the model named polybius/m."));
        let ModelMessage::User {
            content: Content::Text(text),
            ..
        } = &prefix[1]
        else {
            panic!("the second message is the context reminder");
        };
        assert_eq!(
            text,
            "<system-reminder>\nAs you answer the user's questions, you can use the following context:\n# agentsMd\nCodebase and user instructions are shown below. Be sure to adhere to these instructions. IMPORTANT: These instructions OVERRIDE any default behavior and you MUST follow them exactly as written.\n\nContents of /h/CLAUDE.md (user default instructions):\n\nbe terse\n\n# currentDate\nToday's date is 2026-11-26.\n\n      IMPORTANT: this context may or may not be relevant to your tasks. You should not respond to this context unless it is highly relevant to your task.\n</system-reminder>\n"
        );
        assert_eq!(current_date().len(), 10);
    }
}
