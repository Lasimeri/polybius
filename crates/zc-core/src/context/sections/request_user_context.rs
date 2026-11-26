//! Port of `apps/zcode-cli/packages/core/src/context/sections/request-user-context.ts`: the
//! request-level user context block (instruction files and the project memory index), injected
//! as a meta user section under the `# agentsMd` heading.

use std::path::Path;

use zc_contracts::interfaces::context_source_port::UserInstructionSourceScope;

use crate::context::types::{
    ContextCacheHint, ContextInjectionTarget, ContextSection, ContextSource,
    ResolvedUserInstructionSource, ResolvedUserInstructions,
};
use crate::memory::index_content::format_project_memory_index_content;

/// The inputs of the block.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestUserContextInput<'a> {
    /// The instruction files.
    pub user_instructions: Option<&'a ResolvedUserInstructions>,
    /// The text of the memory index.
    pub memory_index_content: Option<&'a str>,
    /// The memory directory.
    pub memory_root: Option<&'a str>,
}

/// The block as a section; `None` when there is nothing to say.
pub fn build_request_user_context_section(
    input: RequestUserContextInput<'_>,
) -> Option<ContextSection> {
    let content = build_request_user_context_content(input)?;
    Some(ContextSection::new(
        "Request User Context",
        ContextSource::RequestUserContext,
        ContextInjectionTarget::MetaUser,
        ContextCacheHint::Dynamic,
        content,
    ))
}

fn build_request_user_context_content(input: RequestUserContextInput<'_>) -> Option<String> {
    let mut sections: Vec<String> = Vec::new();
    if let Some(instructions) = input.user_instructions.and_then(build_instruction_content) {
        sections.push(instructions);
    }
    if let Some(memory) =
        build_project_memory_index_content(input.memory_root, input.memory_index_content)
    {
        sections.push(memory);
    }
    if sections.is_empty() {
        return None;
    }
    // The heading of the aggregate must not be bound to AGENTS.md, or a block holding only the
    // project memory would lack a heading.
    Some(
        [
            "# agentsMd".to_string(),
            "Codebase and user instructions are shown below. Be sure to adhere to these instructions. IMPORTANT: These instructions OVERRIDE any default behavior and you MUST follow them exactly as written.".to_string(),
            String::new(),
            sections.join("\n\n"),
        ]
        .join("\n"),
    )
}

fn build_project_memory_index_content(
    memory_root: Option<&str>,
    index_content: Option<&str>,
) -> Option<String> {
    let memory_root = memory_root.filter(|root| !root.is_empty())?;
    let formatted = format_project_memory_index_content(index_content?);
    if formatted.is_empty() {
        return None;
    }
    let index_path = Path::new(memory_root).join("MEMORY.md");
    Some(
        [
            format!(
                "Contents of {} (user's auto-memory, persists across conversations):",
                index_path.display()
            ),
            String::new(),
            formatted,
        ]
        .join("\n"),
    )
}

fn build_instruction_content(instructions: &ResolvedUserInstructions) -> Option<String> {
    let sections: Vec<String> = normalized_instruction_sources(instructions)
        .iter()
        .filter_map(build_instruction_source_content)
        .collect();
    (!sections.is_empty()).then(|| sections.join("\n\n"))
}

fn normalized_instruction_sources(
    instructions: &ResolvedUserInstructions,
) -> Vec<ResolvedUserInstructionSource> {
    if let Some(sources) = instructions
        .sources
        .as_ref()
        .filter(|sources| !sources.is_empty())
    {
        return sources.clone();
    }
    vec![ResolvedUserInstructionSource {
        scope: UserInstructionSourceScope::Workspace,
        file_path: instructions.file_path.clone(),
        file_name: instructions.file_name.clone(),
        content: instructions.content.clone(),
        bytes_read: instructions.bytes_read,
        size_bytes: instructions.size_bytes,
        truncated: instructions.truncated,
    }]
}

fn build_instruction_source_content(source: &ResolvedUserInstructionSource) -> Option<String> {
    let body = if source.truncated {
        format!(
            "{}\n\n[File truncated: {}]",
            source.content, source.file_name
        )
    } else {
        source.content.clone()
    };
    let trimmed_body = body.trim();
    if trimmed_body.is_empty() {
        return None;
    }
    Some(
        [
            format!(
                "Contents of {} ({}):",
                source.file_path,
                format_instruction_source_scope(source.scope)
            ),
            String::new(),
            trimmed_body.to_string(),
        ]
        .join("\n"),
    )
}

fn format_instruction_source_scope(scope: UserInstructionSourceScope) -> &'static str {
    match scope {
        UserInstructionSourceScope::User => "user default instructions",
        UserInstructionSourceScope::Workspace => "workspace instructions",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(
        scope: UserInstructionSourceScope,
        path: &str,
        content: &str,
    ) -> ResolvedUserInstructionSource {
        ResolvedUserInstructionSource {
            scope,
            file_path: path.to_string(),
            file_name: path.rsplit('/').next().unwrap_or(path).to_string(),
            content: content.to_string(),
            bytes_read: content.len() as i64,
            size_bytes: content.len() as i64,
            truncated: false,
        }
    }

    #[test]
    fn instruction_files_are_listed_under_the_agents_md_heading() {
        let instructions = ResolvedUserInstructions {
            file_path: "/w/AGENTS.md".to_string(),
            file_name: "AGENTS.md".to_string(),
            content: String::new(),
            bytes_read: 0,
            size_bytes: 0,
            truncated: false,
            sources: Some(vec![
                source(
                    UserInstructionSourceScope::User,
                    "/h/CLAUDE.md",
                    "  be terse \n",
                ),
                source(UserInstructionSourceScope::Workspace, "/w/AGENTS.md", "   "),
            ]),
        };
        let section = build_request_user_context_section(RequestUserContextInput {
            user_instructions: Some(&instructions),
            ..RequestUserContextInput::default()
        })
        .unwrap();
        assert_eq!(
            section.content,
            "# agentsMd\nCodebase and user instructions are shown below. Be sure to adhere to these instructions. IMPORTANT: These instructions OVERRIDE any default behavior and you MUST follow them exactly as written.\n\nContents of /h/CLAUDE.md (user default instructions):\n\nbe terse"
        );
        assert_eq!(
            build_request_user_context_section(RequestUserContextInput::default()),
            None
        );
    }

    #[test]
    fn a_truncated_single_file_and_the_memory_index_follow_each_other() {
        let instructions = ResolvedUserInstructions {
            file_path: "/w/AGENTS.md".to_string(),
            file_name: "AGENTS.md".to_string(),
            content: "rules".to_string(),
            bytes_read: 5,
            size_bytes: 9,
            truncated: true,
            sources: None,
        };
        let section = build_request_user_context_section(RequestUserContextInput {
            user_instructions: Some(&instructions),
            memory_index_content: Some("- [A](a.md) hook"),
            memory_root: Some("/m"),
        })
        .unwrap();
        assert!(section.content.ends_with(
            "Contents of /w/AGENTS.md (workspace instructions):\n\nrules\n\n[File truncated: AGENTS.md]\n\nContents of /m/MEMORY.md (user's auto-memory, persists across conversations):\n\n- [A](a.md) hook"
        ));
    }
}
