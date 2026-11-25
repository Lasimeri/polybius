//! Port of `packages/shared/src/tool-identity.ts`: the known tool names of the agent and the
//! tool family each belongs to.

crate::wire_string_enum! {
    /// A known tool name (`ZCODE_KNOWN_TOOL_NAMES[number]`).
    pub enum ZCodeKnownToolName {
        /// `"Read"`
        Read = "Read",
        /// `"Write"`
        Write = "Write",
        /// `"Edit"`
        Edit = "Edit",
        /// `"ApplyPatch"`
        ApplyPatch = "ApplyPatch",
        /// `"Bash"`
        Bash = "Bash",
        /// `"Glob"`
        Glob = "Glob",
        /// `"Grep"`
        Grep = "Grep",
        /// `"WebFetch"`
        WebFetch = "WebFetch",
        /// `"WebSearch"`
        WebSearch = "WebSearch",
        /// `"web_search"`
        WebSearchSnake = "web_search",
        /// `"TodoRead"`
        TodoRead = "TodoRead",
        /// `"TodoWrite"`
        TodoWrite = "TodoWrite",
        /// `"GoalRead"`
        GoalRead = "GoalRead",
        /// `"ReadSessionContext"`
        ReadSessionContext = "ReadSessionContext",
        /// `"AskUserQuestion"`
        AskUserQuestion = "AskUserQuestion",
        /// `"SendMessage"`
        SendMessage = "SendMessage",
        /// `"RespondToCoordinator"`
        RespondToCoordinator = "RespondToCoordinator",
        /// `"TaskOutput"`
        TaskOutput = "TaskOutput",
        /// `"TaskStop"`
        TaskStop = "TaskStop",
        /// `"js"`
        Js = "js",
        /// `"js_reset"`
        JsReset = "js_reset",
        /// `"js_add_node_module_dir"`
        JsAddNodeModuleDir = "js_add_node_module_dir",
        /// `"mcp__node_repl__js"`
        McpNodeReplJs = "mcp__node_repl__js",
        /// `"mcp__node_repl__js_reset"`
        McpNodeReplJsReset = "mcp__node_repl__js_reset",
        /// `"mcp__node_repl__js_add_node_module_dir"`
        McpNodeReplJsAddNodeModuleDir = "mcp__node_repl__js_add_node_module_dir",
        /// `"Agent"`
        Agent = "Agent",
        /// `"Task"`
        Task = "Task",
        /// `"Skill"`
        Skill = "Skill",
        /// `"CreateWorkflow"`
        CreateWorkflow = "CreateWorkflow",
        /// The amendment entry: registered in the workflow family so the confirmation dialog
        /// picks the run confirmation block by family; the tool row side dispatches by name
        /// first (resolveRenderer.ts), so the family fallback does not swallow it.
        AmendWorkflow = "AmendWorkflow",
        /// Hole filling (docs/dynamic-workflow/launch.md "The `FillWorkflowHole` tool"):
        /// registered in the workflow family like AmendWorkflow; the confirmation dialog picks
        /// the run confirmation block by family, the tool row side dispatches by name to the
        /// CreateWorkflow renderer with the hole vocabulary.
        FillWorkflowHole = "FillWorkflowHole",
        /// The wire name is the snake_case submit_result (the only one in the repository), and
        /// the underscore must literally be there: unregistered, the UI identity falls back to
        /// unknown and a dynamic workflow actor's submission lands in the raw fallback renderer.
        SubmitResult = "submit_result",
    }
}

/// `ZCODE_KNOWN_TOOL_NAMES`: every known tool name, in declaration order.
pub const ZCODE_KNOWN_TOOL_NAMES: &[&str] = ZCodeKnownToolName::VALUES;

crate::wire_string_enum! {
    /// The family of a tool.
    pub enum ZCodeToolFamily {
        /// `"file-read"`
        FileRead = "file-read",
        /// `"file-write"`
        FileWrite = "file-write",
        /// `"shell"`
        Shell = "shell",
        /// `"search"`
        Search = "search",
        /// `"web-fetch"`
        WebFetch = "web-fetch",
        /// `"todo"`
        Todo = "todo",
        /// `"ask-user-question"`
        AskUserQuestion = "ask-user-question",
        /// `"agent"`
        Agent = "agent",
        /// `"skill"`
        Skill = "skill",
        /// `"goal"`
        Goal = "goal",
        /// `"session-context"`
        SessionContext = "session-context",
        /// `"message"`
        Message = "message",
        /// `"task-control"`
        TaskControl = "task-control",
        /// `"node-repl"`
        NodeRepl = "node-repl",
        /// `"workflow"`
        Workflow = "workflow",
    }
}

/// `TOOL_FAMILY_BY_NAME`.
const fn tool_family_by_name(name: ZCodeKnownToolName) -> ZCodeToolFamily {
    use ZCodeKnownToolName as N;
    use ZCodeToolFamily as F;
    match name {
        N::Read => F::FileRead,
        N::Write | N::Edit | N::ApplyPatch => F::FileWrite,
        N::Bash => F::Shell,
        N::Glob | N::Grep => F::Search,
        N::WebFetch => F::WebFetch,
        N::WebSearch | N::WebSearchSnake => F::Search,
        N::TodoRead | N::TodoWrite => F::Todo,
        N::GoalRead => F::Goal,
        N::ReadSessionContext => F::SessionContext,
        N::AskUserQuestion => F::AskUserQuestion,
        N::SendMessage | N::RespondToCoordinator => F::Message,
        // Without TaskStop registered the UI identity falls back to unknown and finally lands
        // in the raw fallback renderer.
        N::TaskOutput | N::TaskStop => F::TaskControl,
        N::Js | N::JsReset | N::JsAddNodeModuleDir => F::NodeRepl,
        // node_repl is exposed through MCP, so the tool names that reach the UI carry the MCP
        // prefix. Registering only the old built-in names would make the dedicated REPL
        // renderer fall back to unknown.
        N::McpNodeReplJs | N::McpNodeReplJsReset | N::McpNodeReplJsAddNodeModuleDir => {
            F::NodeRepl
        }
        N::Agent | N::Task => F::Agent,
        N::Skill => F::Skill,
        N::CreateWorkflow | N::AmendWorkflow | N::FillWorkflowHole | N::SubmitResult => {
            F::Workflow
        }
    }
}

/// `normalizeZCodeToolName`: the known tool name matching `value` case-insensitively after
/// trimming, or `None`.
pub fn normalize_zcode_tool_name(value: Option<&str>) -> Option<ZCodeKnownToolName> {
    let normalized = value?.trim_matches(zc_json::number::is_js_whitespace);
    if normalized.is_empty() {
        return None;
    }
    let lower = normalized.to_lowercase();
    ZCodeKnownToolName::ALL
        .iter()
        .copied()
        .find(|name| name.as_str().to_lowercase() == lower)
}

/// `getZCodeToolFamilyForName`.
pub fn get_zcode_tool_family_for_name(value: Option<&str>) -> Option<ZCodeToolFamily> {
    normalize_zcode_tool_name(value).map(tool_family_by_name)
}

/// `isZCodeToolFamily`.
pub fn is_zcode_tool_family(value: Option<&str>, family: ZCodeToolFamily) -> bool {
    get_zcode_tool_family_for_name(value) == Some(family)
}

/// `isZCodeFileContentWriteToolName`: only `Write` writes whole file contents.
pub fn is_zcode_file_content_write_tool_name(value: Option<&str>) -> bool {
    normalize_zcode_tool_name(value) == Some(ZCodeKnownToolName::Write)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_normalize_case_insensitively() {
        assert_eq!(ZCODE_KNOWN_TOOL_NAMES.len(), 33);
        assert_eq!(
            normalize_zcode_tool_name(Some("  bash ")),
            Some(ZCodeKnownToolName::Bash)
        );
        assert_eq!(
            normalize_zcode_tool_name(Some("WEB_SEARCH")),
            Some(ZCodeKnownToolName::WebSearchSnake)
        );
        assert_eq!(normalize_zcode_tool_name(Some("   ")), None);
        assert_eq!(normalize_zcode_tool_name(None), None);
        assert_eq!(normalize_zcode_tool_name(Some("Unknown")), None);
        assert_eq!(
            get_zcode_tool_family_for_name(Some("mcp__node_repl__js")),
            Some(ZCodeToolFamily::NodeRepl)
        );
        assert!(is_zcode_tool_family(Some("submit_result"), ZCodeToolFamily::Workflow));
        assert!(is_zcode_file_content_write_tool_name(Some("write")));
        assert!(!is_zcode_file_content_write_tool_name(Some("Edit")));
    }
}
