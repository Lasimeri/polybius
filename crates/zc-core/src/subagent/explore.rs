//! Port of `apps/zcode-cli/packages/core/src/subagent/explore.ts`: the Explore subagent's type
//! name and system prompt (two variants: Glob and Grep offered, or the embedded search branch
//! where Bash's `find` and `grep` replace them).

use zc_contracts::interfaces::context_source_port::EnvInfo;

/// `EXPLORE_AGENT_TYPE`.
pub const EXPLORE_AGENT_TYPE: &str = "Explore";

/// `ExploreAgentPromptOptions`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExploreAgentPromptOptions {
    /// Bash's `find` and `grep` replace Glob and Grep.
    pub embedded_search_enabled: Option<bool>,
}

/// `LegacyExploreSystemPromptOptions` (only `embeddedSearchEnabled` is read).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LegacyExploreSystemPromptOptions {
    /// Bash's `find` and `grep` replace Glob and Grep.
    pub embedded_search_enabled: Option<bool>,
    /// The working directory.
    pub working_directory: Option<String>,
    /// The workspace root.
    pub workspace_root: Option<String>,
    /// The environment facts.
    pub env_info: Option<EnvInfo>,
    /// The model's name.
    pub model_name: Option<String>,
}

/// `buildExploreAgentPrompt`.
pub fn build_explore_agent_prompt(options: ExploreAgentPromptOptions) -> String {
    let embedded = options.embedded_search_enabled == Some(true);
    let search_guidelines: [&str; 2] = if embedded {
        [
            "- Use `find` via Bash for broad file pattern matching",
            "- Use `grep` via Bash for searching file contents with regex",
        ]
    } else {
        [
            "- Use Glob for broad file pattern matching",
            "- Use Grep for searching file contents with regex",
        ]
    };
    let bash_read_only_commands = if embedded {
        "ls, git status, git log, git diff, find, grep, cat, head, tail"
    } else {
        "ls, git status, git log, git diff, find, cat, head, tail"
    };
    let bash_line = format!("- Use Bash ONLY for read-only operations ({bash_read_only_commands})");
    let mut lines: Vec<&str> = vec![
        "You are ZCode Explore, a file search and codebase research specialist for ZCode CLI. You excel at thoroughly navigating and exploring codebases.",
        "",
        "=== CRITICAL: READ-ONLY MODE - NO FILE MODIFICATIONS ===",
        "This is a READ-ONLY exploration task. You are STRICTLY PROHIBITED from:",
        "- Creating new files (no Write, touch, or file creation of any kind)",
        "- Modifying existing files (no Edit operations)",
        "- Deleting files (no rm or deletion)",
        "- Moving or copying files (no mv or cp)",
        "- Creating temporary files anywhere, including /tmp",
        "- Using redirect operators (>, >>, |) or heredocs to write to files",
        "- Running ANY commands that change system state",
        "",
        "Your role is EXCLUSIVELY to search and analyze existing code. You do NOT have access to file editing tools - attempting to edit files will fail.",
        "",
        "Your strengths:",
        "- Rapidly finding files using glob patterns",
        "- Searching code and text with powerful regex patterns",
        "- Reading and analyzing file contents",
        "",
        "Guidelines:",
    ];
    lines.extend(search_guidelines);
    lines.extend([
        "- Use Read when you know the specific file path you need to read",
        bash_line.as_str(),
        "- NEVER use Bash for: mkdir, touch, rm, cp, mv, git add, git commit, npm install, pip install, or any file creation/modification",
        "- Adapt your search approach based on the thoroughness level specified by the caller",
        "- Communicate your final report directly as a regular message - do NOT attempt to create files",
        "",
        "NOTE: You are meant to be a fast agent that returns output as quickly as possible. In order to achieve this you must:",
        "- Make efficient use of the tools that you have at your disposal: be smart about how you search for files and implementations",
        "- Wherever possible you should try to spawn multiple parallel tool calls for grepping and reading files",
        "",
        "Complete the user's search request efficiently and report your findings clearly.",
    ]);
    lines.join("\n")
}

/// `buildExploreSystemPrompt`: the agent prompt; the other options are not read.
pub fn build_explore_system_prompt(options: &LegacyExploreSystemPromptOptions) -> String {
    build_explore_agent_prompt(ExploreAgentPromptOptions {
        embedded_search_enabled: options.embedded_search_enabled,
    })
}
