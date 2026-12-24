//! Port of `apps/zcode-cli/packages/core/src/subagent/profile.ts`: the two built-in agent
//! profiles (general-purpose, Explore), the active profile list (`normalizeAgentProfiles`: the
//! built-ins, then every given profile, a profile of the same name replacing the earlier one in
//! its place), and the one-line description of a profile the agent listing shows.
//!
//! It also holds the CLI's loader of the Markdown profiles the user wrote (BRIEF-17), ported
//! from `apps/zcode-cli/packages/bootstrap/src/subagents.ts` (`loadZCodeAgentProfiles`,
//! `listMarkdownFiles`, `readAgentState`, `normalizeBuiltInSelectionOverrides`) and
//! `bootstrap/src/runtime-subagents/index.ts` (`parseRuntimeSubagentConfig`), because the chat
//! screen does not depend on zc-bootstrap and that crate's file is not lane t3's (lanes/t3/
//! REQUESTS.md). What it reads (pinned by lanes/t3/profile_probe.ts, `L.*`):
//! - the files `*.md` / `*.markdown` (any case) directly in `<storage>/agents` (source user),
//!   `<working directory>/.zcode/agents` (source project) and `<added directory>/.zcode/agents`
//!   for every added directory but the working directory (source project, the name prefixed
//!   `<directory name>/`); not subdirectories, not other files, not `<storage>/cli/agents`, not
//!   `~/.zcode/agents`; each directory's files in `localeCompare` order of their paths;
//! - `<storage>/v2/agents-state.json`: the user agents switched off (`disabledAgentIds`, state
//!   id `user:user:<name lowercased>`) and the model overrides of the two built-ins.
//!
//! Every file is parsed by zc-shared's `parseAgentProfileFromMarkdown`; a file without front
//! matter or without a name or description is left out with a diagnostic, a bad memory scope
//! keeps the profile and adds one, bad `mcpServers` leaves it out. A later profile of a name
//! replaces an earlier one where the list is normalized (the project's after the user's, the
//! later file of one directory after the earlier).
//!
//! Differences: the original rewrites legacy provider ids in the user's Markdown files and in
//! the state file in place before it reads them (`migrateUserSubagentMarkdown`,
//! `migrateSubagentStateFile`); this loader applies the same migrations to what it read and
//! writes nothing. A directory or file that cannot be read (other than a missing directory) makes
//! the original's start fail; here it is one diagnostic `agent_read_failed` and the rest loads.
//! Plugin agents (`loadPluginAgentTemplates`, `resolvePluginAgentProfiles`) are not ported: the
//! screen has no plugins.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;
use zc_libs::locale_compare::{CompareOptions, locale_compare};
use zc_shared::model_selection::{ModelSelection, model_selection_schema};
use zc_shared::subagent_markdown_selection::migrate_subagent_markdown_provider;
use zc_shared::subagent_profile_parser::ParseAgentProfileInput;
use zc_shared::subagent_runtime_config::{
    BuiltInModelSelectionOverrides, SubagentRuntimeState, resolve_subagent_runtime_profiles,
};
use zc_shared::subagent_state_migration::import_subagent_state_selections;
use zc_shared::subagents_types::AgentColor;

pub use zc_shared::subagent_profile::{
    AgentMemoryScope, AgentProfile, AgentProfileLoadResult, AgentProfileParseDiagnostic,
    AgentProfileSource,
};
pub use zc_shared::subagent_profile_parser::parse_agent_profile_from_markdown;
pub use zc_shared::subagents_types::AgentPermissionMode;

use crate::subagent::explore::EXPLORE_AGENT_TYPE;
use crate::subagent::explore_tools::format_explore_allowed_tools_for_agent_description;
use crate::subagent::general_purpose::{
    GENERAL_PURPOSE_AGENT_TYPE, build_general_purpose_system_prompt,
};
use crate::subagent::tool_policy::filter_subagent_child_tool_names;

/// `DEFAULT_SUBAGENT_TYPE`.
pub const DEFAULT_SUBAGENT_TYPE: &str = GENERAL_PURPOSE_AGENT_TYPE;

/// The directory of agent profiles in the user data root and in a project directory.
const AGENTS_DIR: &str = "agents";

/// `BuiltInSubagentModelSelectionOverrides`: a model selection per built-in type.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BuiltInSubagentModelSelectionOverrides {
    /// For general-purpose.
    pub general_purpose: Option<ModelSelection>,
    /// For Explore.
    pub explore: Option<ModelSelection>,
}

/// `createBuiltInExploreAgentProfile`.
pub fn create_built_in_explore_agent_profile(
    model_selection: Option<ModelSelection>,
) -> AgentProfile {
    AgentProfile {
        background: None,
        color: Some(AgentColor::Cyan),
        description: "Read-only search agent for broad fan-out searches - when answering means sweeping many files, directories, or naming conventions and you only need the conclusion, not the file dumps. It reads excerpts rather than whole files, so it locates code; it doesn't review or audit it. Specify search breadth: \"medium\" for moderate exploration, \"very thorough\" for multiple locations and naming conventions.".to_string(),
        disallowed_tools: None,
        inject_agents_md: Some(false),
        max_turns: None,
        mcp_servers: None,
        memory: None,
        model_selection,
        name: EXPLORE_AGENT_TYPE.to_string(),
        path: None,
        permission_mode: None,
        permission_mode_restrict_only: None,
        skills: None,
        source: AgentProfileSource::BuiltIn,
        system_prompt: String::new(),
        tools: Some(
            ["Bash", "Glob", "Grep", "Read", "WebFetch", "WebSearch", "TodoWrite"]
                .iter()
                .map(|tool| tool.to_string())
                .collect(),
        ),
    }
}

/// `isBuiltInExploreAgentProfile`: a user or project profile may take Explore's name, so the
/// built-in behaviour goes by name and source together.
pub fn is_built_in_explore_agent_profile(profile: &AgentProfile) -> bool {
    profile.name == EXPLORE_AGENT_TYPE && profile.source == AgentProfileSource::BuiltIn
}

/// `normalizeAgentProfiles`: general-purpose, Explore, then `profiles`; a later profile of the
/// same name replaces the earlier one and keeps its place (a `Map`'s insertion order).
pub fn normalize_agent_profiles(
    profiles: &[AgentProfile],
    built_in_model_selection_overrides: Option<&BuiltInSubagentModelSelectionOverrides>,
) -> Vec<AgentProfile> {
    let overrides = built_in_model_selection_overrides
        .cloned()
        .unwrap_or_default();
    let mut active: Vec<AgentProfile> = vec![
        create_built_in_general_purpose_agent_profile(overrides.general_purpose),
        create_built_in_explore_agent_profile(overrides.explore),
    ];
    for profile in profiles {
        match active.iter_mut().find(|known| known.name == profile.name) {
            Some(known) => *known = profile.clone(),
            None => active.push(profile.clone()),
        }
    }
    active
}

/// `createBuiltInGeneralPurposeAgentProfile`. The built-in profiles carry an explicit color, so
/// that the UI does not hash general-purpose's name into red.
pub fn create_built_in_general_purpose_agent_profile(
    model_selection: Option<ModelSelection>,
) -> AgentProfile {
    AgentProfile {
        background: None,
        color: Some(AgentColor::Blue),
        description: "General-purpose agent for researching complex questions, searching for code, and executing multi-step tasks. When you are searching for a keyword or file and are not confident that you will find the right match in the first few tries use this agent to perform the search for you.".to_string(),
        disallowed_tools: None,
        inject_agents_md: Some(true),
        max_turns: None,
        mcp_servers: None,
        memory: None,
        model_selection,
        name: DEFAULT_SUBAGENT_TYPE.to_string(),
        path: None,
        permission_mode: None,
        permission_mode_restrict_only: None,
        skills: None,
        source: AgentProfileSource::BuiltIn,
        system_prompt: build_general_purpose_system_prompt(),
        tools: Some(vec!["*".to_string()]),
    }
}

/// `formatAgentProfilesForPrompt`: the heading and one line per active profile.
pub fn format_agent_profiles_for_prompt(
    profiles: &[AgentProfile],
    embedded_search_enabled: Option<bool>,
) -> Option<String> {
    let active = normalize_agent_profiles(profiles, None);
    if active.is_empty() {
        return None;
    }
    let mut lines = vec!["Available agent types and the tools they have access to:".to_string()];
    lines.extend(
        active
            .iter()
            .map(|profile| format_agent_profile_for_prompt(profile, embedded_search_enabled)),
    );
    Some(lines.join("\n"))
}

/// `formatAgentProfileForPrompt`: `- <name>: <description>` and the tools in parentheses.
pub fn format_agent_profile_for_prompt(
    profile: &AgentProfile,
    embedded_search_enabled: Option<bool>,
) -> String {
    let tool_text = if is_built_in_explore_agent_profile(profile) {
        Some(format_explore_allowed_tools_for_agent_description(
            embedded_search_enabled,
        ))
    } else {
        profile.tools.as_ref().map(|tools| {
            filter_subagent_child_tool_names(tools, profile.disallowed_tools.as_deref()).join(", ")
        })
    };
    match tool_text.filter(|text| !text.is_empty()) {
        Some(tools) => format!(
            "- {}: {} (Tools: {tools})",
            profile.name, profile.description
        ),
        None => format!("- {}: {}", profile.name, profile.description),
    }
}

/// `agentProfileDisplayName`: the name, and the file name of its definition when it has one.
pub fn agent_profile_display_name(profile: &AgentProfile) -> String {
    match &profile.path {
        Some(path) if !path.is_empty() => {
            let base = Path::new(path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{} ({base})", profile.name)
        }
        _ => profile.name.clone(),
    }
}

/// Where [`load_zcode_agent_profiles`] looks (`LoadZCodeAgentProfilesInput`).
#[derive(Debug, Clone, Copy)]
pub struct LoadZCodeAgentProfilesInput<'a> {
    /// The storage root (`config.storage.dir` resolved: `~/.polybius` by default).
    pub storage_root: &'a Path,
    /// The session's working directory.
    pub working_directory: &'a Path,
    /// The directories added to the session (`additionalDirectories`).
    pub additional_directories: &'a [PathBuf],
}

/// What [`load_zcode_agent_profiles`] found (`LoadZCodeAgentProfilesResult`; the plugin agents'
/// model overrides are not kept, the screen has no plugins).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadZCodeAgentProfilesResult {
    /// The model overrides of the built-in agents (from the state file).
    pub built_in_model_selection_overrides: BuiltInSubagentModelSelectionOverrides,
    /// What could not be loaded as written, in file order.
    pub diagnostics: Vec<AgentProfileParseDiagnostic>,
    /// The enabled profiles, in file order (not normalized).
    pub profiles: Vec<AgentProfile>,
}

/// `loadZCodeAgentProfiles` (without the plugin agents): the user's, the project's and the
/// added directories' Markdown profiles and the state file. Reads files, writes none.
pub fn load_zcode_agent_profiles(
    input: LoadZCodeAgentProfilesInput<'_>,
) -> LoadZCodeAgentProfilesResult {
    // Ruling R-ROOT-1 (project level): a project's agents are read from `.polybius/agents` and
    // then `.zcode/agents` (not the latter in the home directory, ruling R-ROOT-2); a profile
    // under the original's name whose name a profile under the polybius name already has is
    // replaced by it (dropped below).
    let project_roots = |directory: &Path| -> Vec<PathBuf> {
        zc_shared::project_names::listed_directories(directory, &[AGENTS_DIR])
    };
    let mut roots: Vec<(PathBuf, AgentProfileSource, Option<String>)> = vec![(
        input.storage_root.join(AGENTS_DIR),
        AgentProfileSource::User,
        None,
    )];
    roots.extend(
        project_roots(input.working_directory)
            .into_iter()
            .map(|root| (root, AgentProfileSource::Project, None)),
    );
    let working = resolve_path(input.working_directory);
    let mut added: Vec<PathBuf> = Vec::new();
    for directory in input
        .additional_directories
        .iter()
        .map(|path| resolve_path(path))
    {
        if added.contains(&directory) {
            continue;
        }
        added.push(directory.clone());
        if directory == working {
            continue;
        }
        let namespace = directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        roots.extend(
            project_roots(&directory)
                .into_iter()
                .map(|root| (root, AgentProfileSource::Project, Some(namespace.clone()))),
        );
    }
    // (root, profile name) of every profile loaded, for the replacement rule.
    let mut loaded: Vec<(PathBuf, String)> = Vec::new();
    let state = read_agent_state(input.storage_root);
    let mut diagnostics = Vec::new();
    let mut profiles = Vec::new();
    for (root, source, namespace) in roots {
        let files = match list_markdown_files(&root) {
            Ok(files) => files,
            Err(error) => {
                diagnostics.push(read_failed(&root, &error));
                continue;
            }
        };
        for path in files {
            let content = match std::fs::read(&path) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(error) => {
                    diagnostics.push(read_failed(&path, &error));
                    continue;
                }
            };
            // The user's files are migrated in place before the original reads them.
            let content = if source == AgentProfileSource::User {
                migrate_subagent_markdown_provider(&content)
            } else {
                content
            };
            let path_text = path.to_string_lossy();
            let parsed = parse_agent_profile_from_markdown(ParseAgentProfileInput {
                content: &content,
                path: Some(&path_text),
                source,
            });
            diagnostics.extend(parsed.diagnostic);
            if let Some(mut profile) = parsed.profile {
                if let Some(namespace) = &namespace {
                    profile.name = format!("{namespace}/{}", profile.name);
                }
                let ported_root = zc_shared::project_names::port_path(&root);
                if ported_root != root
                    && loaded
                        .iter()
                        .any(|(from, name)| *from == ported_root && *name == profile.name)
                {
                    continue;
                }
                loaded.push((root.clone(), profile.name.clone()));
                profiles.push(profile);
            }
        }
    }
    let resolved = resolve_subagent_runtime_profiles(&profiles, &state);
    LoadZCodeAgentProfilesResult {
        built_in_model_selection_overrides: BuiltInSubagentModelSelectionOverrides {
            general_purpose: resolved.built_in_model_selection_overrides.general_purpose,
            explore: resolved.built_in_model_selection_overrides.explore,
        },
        diagnostics,
        profiles: resolved.profiles,
    }
}

/// The screen's diagnostic of a directory or file it could not read (the original's start fails
/// with the error instead).
fn read_failed(path: &Path, error: &std::io::Error) -> AgentProfileParseDiagnostic {
    let path = path.to_string_lossy().into_owned();
    AgentProfileParseDiagnostic {
        code: "agent_read_failed".to_string(),
        message: format!("Failed to read agent profiles: {path}: {error}"),
        path: Some(path),
    }
}

/// `listMarkdownFiles`: the files (not links, not directories) directly in `root` whose name
/// ends with `.md` or `.markdown` in any case (`/\.(md|markdown)$/iu`), in `localeCompare` order
/// of their paths; a missing root (or one that is no directory) has none.
fn list_markdown_files(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                || error.raw_os_error() == Some(libc::ENOTDIR) =>
        {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error),
    };
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        if !is_markdown_name(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let path = root.join(entry.file_name());
        files.push((path.to_string_lossy().into_owned(), path));
    }
    // Node lists a directory sorted by the bytes of the names; paths that compare equal keep that
    // order.
    files.sort();
    files.sort_by(|left, right| locale_compare(&left.0, &right.0, CompareOptions::default()));
    Ok(files.into_iter().map(|(_, path)| path).collect())
}

/// `/\.(md|markdown)$/iu`: the `u` flag's case folding also maps the Kelvin sign to `k`.
fn is_markdown_name(name: &str) -> bool {
    let folded: Vec<char> = name
        .chars()
        .map(|c| match c {
            '\u{212a}' => 'k',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    [".md", ".markdown"].iter().any(|suffix| {
        let suffix: Vec<char> = suffix.chars().collect();
        folded.ends_with(&suffix)
    })
}

/// `path.resolve`: absolute against the process's directory, `.` and `..` folded, without
/// following links.
fn resolve_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path)
    };
    let mut resolved = PathBuf::from("/");
    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Normal(part) => resolved.push(part),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    resolved
}

/// `readAgentState` over the state file as `migrateSubagentStateFile` leaves it: the switched
/// off agents and the built-ins' overrides; any read or parse failure is the empty state.
fn read_agent_state(storage_root: &Path) -> SubagentRuntimeState {
    let path = storage_root.join("v2").join("agents-state.json");
    let Some(Value::Object(object)) = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
    else {
        return SubagentRuntimeState::default();
    };
    let object = import_subagent_state_selections(&object);
    let disabled_agent_ids = match object.get("disabledAgentIds") {
        Some(Value::Array(ids)) => ids
            .iter()
            .filter_map(Value::as_str)
            .filter(|id| {
                !id.trim_matches(zc_json::number::is_js_whitespace)
                    .is_empty()
            })
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    SubagentRuntimeState {
        disabled_agent_ids,
        built_in_model_selection_overrides: normalize_built_in_selection_overrides(
            object.get("builtInModelSelectionOverrides"),
        ),
        plugin_agent_model_selection_overrides: Default::default(),
    }
}

/// `normalizeBuiltInSelectionOverrides`: each built-in's selection when it is a valid one.
fn normalize_built_in_selection_overrides(
    structured: Option<&Value>,
) -> BuiltInModelSelectionOverrides {
    let selection = |name: &str| -> Option<ModelSelection> {
        let candidate = structured?.as_object()?.get(name)?;
        let parsed = model_selection_schema().parse(candidate).ok()?;
        serde_json::from_value(parsed).ok()
    };
    BuiltInModelSelectionOverrides {
        explore: selection("Explore"),
        general_purpose: selection("general-purpose"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project_profile(name: &str) -> AgentProfile {
        AgentProfile {
            source: AgentProfileSource::Project,
            name: name.to_string(),
            description: "Mine.".to_string(),
            tools: Some(vec!["Read".to_string(), "ExitPlanMode".to_string()]),
            path: Some("/p/.zcode/agents/mine.md".to_string()),
            ..create_built_in_explore_agent_profile(None)
        }
    }

    /// The rows of the site `profile` in lanes/t23/locale_compare_probe.out: the original under node.
    #[test]
    fn the_order_of_files_equals_the_original() {
        let base = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("profile-order-{}", std::process::id()));
        let mut rows = 0;
        let mut wrong = Vec::new();
        for line in include_str!("../../../../lanes/t23/locale_compare_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            if row["site"] != "profile" {
                continue;
            }
            rows += 1;
            let root = base.join(row["case"].as_str().expect("a case"));
            std::fs::create_dir_all(&root).expect("mkdir");
            for name in row["names"].as_array().expect("names") {
                let name = name.as_str().expect("a name");
                std::fs::write(root.join(format!("{name}.md")), "").expect("write");
            }
            let files = list_markdown_files(&root).expect("a listing");
            let name = |path: &PathBuf| path.file_stem().map(|it| it.to_string_lossy().into());
            let answer: Vec<String> = files.iter().filter_map(name).collect();
            let expected = row["out"].as_array().expect("out");
            assert_eq!(answer.len(), expected.len());
            if let Some(at) = (0..answer.len()).find(|at| expected[*at] != answer[*at]) {
                let (case, want) = (&row["case"], &expected[at]);
                wrong.push(format!("{case} at {at}: {want}, not {:?}", answer[at]));
            }
        }
        assert_eq!(rows, 5);
        std::fs::remove_dir_all(&base).expect("remove the scratch directory");
        assert!(wrong.is_empty(), "{} rows differ: {wrong:?}", wrong.len());
    }

    #[test]
    fn same_named_profiles_replace_the_built_ins_in_place() {
        let active = normalize_agent_profiles(
            &[project_profile("reviewer"), project_profile("Explore")],
            None,
        );
        let names: Vec<&str> = active.iter().map(|profile| profile.name.as_str()).collect();
        assert_eq!(names, ["general-purpose", "Explore", "reviewer"]);
        assert_eq!(active[1].source, AgentProfileSource::Project);
        // A project profile named Explore is no built-in: its own tools, minus the plan tools.
        assert_eq!(
            format_agent_profile_for_prompt(&active[1], None),
            "- Explore: Mine. (Tools: Read)"
        );
        assert_eq!(agent_profile_display_name(&active[2]), "reviewer (mine.md)");
        assert_eq!(agent_profile_display_name(&active[0]), "general-purpose");
    }

    /// The files of lanes/t3/profile_probe.ts under `base` (a scratch directory): `home` holds
    /// the storage root `.polybius`, `project` the working directory, `extra-dir` an added one.
    fn write_probe_files(base: &Path) {
        let md = |front: &str, body: &str| format!("---\n{front}\n---\n{body}");
        let user = base.join("home/.polybius/agents");
        let project = base.join("project/.zcode/agents");
        let files: Vec<(PathBuf, String)> = vec![
            (user.join("u-reviewer.md"), md("name: reviewer\ndescription: Reviews code.\\nSecond line.\ntools: Read, Grep(*.rs) Glob, Bash, ExitPlanMode, Agent, Write\ndisallowedTools: Grep\nmodel: zai/glm-alt\nthoughtLevel: high\ncolor: green\nmaxTurns: 3\ninjectAgentsMd: false", "\nYou review code. MARK:reviewer\n\nSecond paragraph.\n\n")),
            (user.join("u-planner.md"), md("name: planner\ndescription: Plans.\npermissionMode: plan\ntools:\n  - Bash\n  - Read", "MARK:planner")),
            (user.join("u-yolo.md"), md("name: yolo-agent\ndescription: Runs freely.\npermissionMode: bypassPermissions\ntools: Bash", "MARK:yolo")),
            (user.join("u-bg.md"), md("name: bg-worker\ndescription: Works in the background.\nbackground: true", "MARK:bg")),
            (user.join("u-badmodel.md"), md("name: bad-model\ndescription: Names a model nobody has.\nmodel: nowhere/none", "MARK:badmodel")),
            (user.join("u-shadow.md"), md("name: Explore\ndescription: User explore.\ntools: Read", "MARK:userexplore")),
            (user.join("u-dup.md"), md("name: shared\ndescription: From the user.", "MARK:shareduser")),
            (user.join("u-off.md"), md("name: off-agent\ndescription: Disabled in the state file.", "MARK:off")),
            (user.join("u-broken.md"), "No front matter here.\n".to_string()),
            (user.join("u-nodesc.md"), md("name: nodesc", "body")),
            (user.join("u-noname.md"), md("description: no name", "body")),
            (user.join("u-badmem.md"), md("name: memo\ndescription: Bad memory scope.\nmemory: global", "MARK:memo")),
            (user.join("u-badmcp.md"), md("name: mcp-bad\ndescription: Bad servers.\nmcpServers:\n  - name: x", "body")),
            (user.join("UPPER.MD"), md("name: upper\ndescription: Upper-case extension.", "MARK:upper")),
            (user.join("notes.txt"), md("name: txt\ndescription: Not markdown.", "x")),
            (user.join("sub/inner.md"), md("name: inner\ndescription: In a subdirectory.", "x")),
            (base.join("home/.polybius/cli/agents/clidir.md"), md("name: clidir\ndescription: Under cli/agents.", "x")),
            (base.join("home/.zcode/agents/homezcode.md"), md("name: homezcode\ndescription: Under ~/.zcode/agents.", "x")),
            (project.join("p-dup.md"), md("name: shared\ndescription: From the project.\npermissionMode: bypassPermissions\ntools: Bash", "MARK:sharedproject")),
            (project.join("p-gp.md"), md("name: general-purpose\ndescription: Project GP.", "MARK:projectgp")),
            (project.join("p-empty.md"), md("name: empty-tools\ndescription: Empty tools list.\ntools: []", "MARK:empty")),
            (project.join("p-bare.md"), md("name: bare-tools\ndescription: Bare tools key.\ntools:", "MARK:bare")),
            (project.join("p-skills.md"), md("name: skilled\ndescription: Has skills.\nskills: alpha, beta\ntools: Read", "MARK:skilled")),
            (project.join("a-first.md"), md("name: twin\ndescription: Twin a.", "MARK:twina")),
            (project.join("b-second.md"), md("name: twin\ndescription: Twin b.", "MARK:twinb")),
            (base.join("extra-dir/.zcode/agents/x.md"), md("name: extra\ndescription: From an added directory.", "MARK:extra")),
            (base.join("home/.polybius/v2/agents-state.json"), r#"{"disabledAgentIds":["user:user:off-agent"],"builtInModelSelectionOverrides":{"Explore":{"providerId":"zai","modelId":"glm-alt"}}}"#.to_string()),
        ];
        for (path, content) in files {
            std::fs::create_dir_all(path.parent().expect("parent")).expect("scratch directory");
            std::fs::write(&path, content).expect("scratch file");
        }
    }

    #[test]
    fn the_loader_reads_the_directories_the_original_reads() {
        let base = std::env::current_exe()
            .expect("test executable")
            .parent()
            .expect("its directory")
            .join("t3-profile-loader-scratch");
        write_probe_files(&base);
        let loaded = load_zcode_agent_profiles(LoadZCodeAgentProfilesInput {
            storage_root: &base.join("home/.polybius"),
            working_directory: &base.join("project"),
            additional_directories: &[base.join("extra-dir"), base.join("project/./")],
        });
        // lanes/t3/profile_probe.ts `L.names`.
        let names: Vec<String> = loaded
            .profiles
            .iter()
            .map(|profile| {
                let source = serde_json::to_value(profile.source).expect("source");
                format!("{}:{}", source.as_str().unwrap_or_default(), profile.name)
            })
            .collect();
        assert_eq!(
            names,
            [
                "user:memo",
                "user:bad-model",
                "user:bg-worker",
                "user:shared",
                "user:planner",
                "user:reviewer",
                "user:Explore",
                "user:yolo-agent",
                "user:upper",
                "project:twin",
                "project:twin",
                "project:bare-tools",
                "project:shared",
                "project:empty-tools",
                "project:general-purpose",
                "project:skilled",
                "project:extra-dir/extra"
            ]
        );
        // `L.profile.*`: whole profiles as the original builds them.
        let at = |path: &str| format!("{}/{path}", base.display());
        let profile = |name: &str, source: &str| {
            let found = loaded
                .profiles
                .iter()
                .rev()
                .find(|profile| {
                    profile.name == name
                        && serde_json::to_value(profile.source).ok()
                            == Some(serde_json::json!(source))
                })
                .expect("profile");
            serde_json::to_value(found).expect("profile json")
        };
        assert_eq!(
            profile("reviewer", "user"),
            serde_json::json!({"name":"reviewer","description":"Reviews code.\nSecond line.","source":"user","systemPrompt":"You review code. MARK:reviewer\n\nSecond paragraph.","path":at("home/.polybius/agents/u-reviewer.md"),"modelSelection":{"providerId":"zai","modelId":"glm-alt","options":{"reasoningLevel":"high"}},"color":"green","maxTurns":3,"tools":["Read","Grep","Glob","Bash","ExitPlanMode","Agent","Write"],"disallowedTools":["Grep"],"injectAgentsMd":false})
        );
        assert_eq!(
            profile("shared", "project"),
            serde_json::json!({"name":"shared","description":"From the project.","source":"project","systemPrompt":"MARK:sharedproject","path":at("project/.zcode/agents/p-dup.md"),"tools":["Bash"]})
        );
        assert_eq!(
            profile("planner", "user"),
            serde_json::json!({"name":"planner","description":"Plans.","source":"user","systemPrompt":"MARK:planner","path":at("home/.polybius/agents/u-planner.md"),"permissionMode":"plan","tools":["Bash","Read"]})
        );
        assert_eq!(
            profile("empty-tools", "project"),
            serde_json::json!({"name":"empty-tools","description":"Empty tools list.","source":"project","systemPrompt":"MARK:empty","path":at("project/.zcode/agents/p-empty.md"),"tools":[]})
        );
        assert_eq!(
            profile("bare-tools", "project"),
            serde_json::json!({"name":"bare-tools","description":"Bare tools key.","source":"project","systemPrompt":"MARK:bare","path":at("project/.zcode/agents/p-bare.md")})
        );
        assert_eq!(
            profile("skilled", "project"),
            serde_json::json!({"name":"skilled","description":"Has skills.","source":"project","systemPrompt":"MARK:skilled","path":at("project/.zcode/agents/p-skills.md"),"tools":["Read"],"skills":["alpha","beta"]})
        );
        assert_eq!(
            profile("extra-dir/extra", "project"),
            serde_json::json!({"name":"extra-dir/extra","description":"From an added directory.","source":"project","systemPrompt":"MARK:extra","path":at("extra-dir/.zcode/agents/x.md")})
        );
        assert_eq!(
            profile("memo", "user"),
            serde_json::json!({"name":"memo","description":"Bad memory scope.","source":"user","systemPrompt":"MARK:memo","path":at("home/.polybius/agents/u-badmem.md")})
        );
        // `L.diagnostics`, in file order.
        let diagnostic = |code: &str, message: &str, file: &str| AgentProfileParseDiagnostic {
            code: code.to_string(),
            message: format!("{message}: {}", at(file)),
            path: Some(at(file)),
        };
        assert_eq!(
            loaded.diagnostics,
            [
                diagnostic(
                    "agent_invalid_mcp_servers",
                    "Agent frontmatter mcpServers must be a list of parent server names",
                    "home/.polybius/agents/u-badmcp.md"
                ),
                diagnostic(
                    "agent_invalid_memory_scope",
                    "Agent frontmatter memory must be user, project, or local",
                    "home/.polybius/agents/u-badmem.md"
                ),
                diagnostic(
                    "agent_missing_frontmatter",
                    "Agent Markdown must include frontmatter",
                    "home/.polybius/agents/u-broken.md"
                ),
                diagnostic(
                    "agent_missing_required_frontmatter",
                    "Agent frontmatter must include description",
                    "home/.polybius/agents/u-nodesc.md"
                ),
                diagnostic(
                    "agent_missing_required_frontmatter",
                    "Agent frontmatter must include name",
                    "home/.polybius/agents/u-noname.md"
                ),
            ]
        );
        // `L.builtInOverrides`.
        assert_eq!(
            loaded.built_in_model_selection_overrides,
            BuiltInSubagentModelSelectionOverrides {
                general_purpose: None,
                explore: Some(ModelSelection {
                    provider_id: "zai".to_string(),
                    model_id: "glm-alt".to_string(),
                    options: None
                }),
            }
        );
        // The active list (`P.*.listing`, `P.extra/extra.result`): the project's shadow of
        // general-purpose and the user's of Explore in the built-ins' places, the later twin.
        let active = normalize_agent_profiles(
            &loaded.profiles,
            Some(&loaded.built_in_model_selection_overrides),
        );
        let order: Vec<&str> = active.iter().map(|profile| profile.name.as_str()).collect();
        assert_eq!(
            order.join(", "),
            "general-purpose, Explore, memo, bad-model, bg-worker, shared, planner, reviewer, yolo-agent, upper, twin, bare-tools, empty-tools, skilled, extra-dir/extra"
        );
        assert_eq!(active[0].description, "Project GP.");
        assert_eq!(active[1].description, "User explore.");
        assert_eq!(active[10].description, "Twin b.");
    }

    #[test]
    fn markdown_names_match_as_the_originals_pattern() {
        assert!(is_markdown_name("a.md"));
        assert!(is_markdown_name("UPPER.MD"));
        assert!(is_markdown_name("b.MarkDown"));
        assert!(is_markdown_name("c.mar\u{212a}down"));
        assert!(!is_markdown_name("notes.txt"));
        assert!(!is_markdown_name("md"));
        assert!(!is_markdown_name("x.mdx"));
    }

    #[test]
    fn the_prompt_listing_has_its_heading() {
        let listing = format_agent_profiles_for_prompt(&[], None).expect("two built-ins");
        let lines: Vec<&str> = listing.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            "Available agent types and the tools they have access to:"
        );
        assert!(lines[1].starts_with("- general-purpose: General-purpose agent"));
        assert!(lines[1].ends_with("(Tools: *)"));
        assert!(
            lines[2].ends_with("(Tools: Glob, Grep, Read, Bash, WebFetch, WebSearch, TodoWrite)")
        );
    }
}
