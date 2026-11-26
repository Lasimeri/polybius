//! Port of `apps/zcode-cli/packages/core/src/context/sections/env-info.ts`: the `# Environment`
//! block and the git snapshot section.

use zc_contracts::interfaces::context_source_port::GitStatus;

use crate::context::types::{
    ContextCacheHint, ContextInjectionTarget, ContextModel, ContextSection, ContextSource, EnvInfo,
};

const ENVIRONMENT_HEADING: &str = "# Environment";
const WORKING_DIRECTORY_LABEL: &str = "Primary working directory";
const ADDITIONAL_DIRECTORIES_LABEL: &str = "Additional directories";
const IS_GIT_REPOSITORY_LABEL: &str = "Is a git repository";
const PLATFORM_LABEL: &str = "Platform";
const SHELL_LABEL: &str = "Shell";
const OS_VERSION_LABEL: &str = "OS Version";
const YES_LABEL: &str = "yes";
const NO_LABEL: &str = "no";
const GIT_SYSTEM_CONTEXT_PREFIX: &str = "gitStatus: This is the git status at the start of the conversation. Note that this status is a snapshot in time, and will not update during the conversation.";
const CURRENT_BRANCH_LABEL: &str = "Current branch";
const MAIN_BRANCH_LABEL: &str = "Main branch (you will usually use this for PRs)";
const GIT_USER_LABEL: &str = "Git user";
const STATUS_LABEL: &str = "Status";
const RECENT_COMMITS_LABEL: &str = "Recent commits";
const CLEAN_GIT_STATUS: &str = "(clean)";
const DIRTY_GIT_STATUS: &str = "(dirty)";
const UNKNOWN_GIT_STATUS: &str = "(unknown)";

/// The environment section.
pub fn build_env_info_section(
    env_info: &EnvInfo,
    model: Option<&ContextModel>,
    additional_directories: &[String],
) -> ContextSection {
    ContextSection::new(
        "Environment Info",
        ContextSource::EnvInfo,
        ContextInjectionTarget::System,
        ContextCacheHint::Dynamic,
        build_env_info_content(env_info, model, additional_directories),
    )
}

/// The git snapshot section; `None` outside a git repository.
pub fn build_git_system_context_section(env_info: &EnvInfo) -> Option<ContextSection> {
    if !is_env_info_git_repository(env_info) {
        return None;
    }
    Some(ContextSection::new(
        "System Context",
        ContextSource::SystemContext,
        ContextInjectionTarget::System,
        ContextCacheHint::Dynamic,
        build_git_system_context_content(env_info),
    ))
}

fn build_env_info_content(
    info: &EnvInfo,
    model: Option<&ContextModel>,
    additional_directories: &[String],
) -> String {
    let has_git_repository = is_env_info_git_repository(info);
    let mut lines: Vec<String> = vec![
        ENVIRONMENT_HEADING.to_string(),
        "You have been invoked in the following environment:".to_string(),
        format!("- {WORKING_DIRECTORY_LABEL}: {}", info.cwd),
    ];
    // Additional directories used to reach only capability discovery, so the model could not see
    // their scope; only the paths resolved for this run are shown.
    if !additional_directories.is_empty() {
        lines.push(format!("- {ADDITIONAL_DIRECTORIES_LABEL}:"));
        lines.extend(
            additional_directories
                .iter()
                .map(|path| format!("  - {path}")),
        );
    }
    lines.push(format!(
        "- {IS_GIT_REPOSITORY_LABEL}: {}",
        if has_git_repository {
            YES_LABEL
        } else {
            NO_LABEL
        }
    ));
    lines.push(format!("- {PLATFORM_LABEL}: {}", info.platform));
    lines.push(format!("- {SHELL_LABEL}: {}", info.shell));
    lines.push(format!("- {OS_VERSION_LABEL}: {}", info.os_version));
    // Old environment snapshots may carry a historic model field; rendering reads only the
    // model this step actually runs.
    if let Some(model) = model {
        lines.push(format!(
            "- You are powered by the model named {}/{}.",
            model.provider_id, model.model_id
        ));
    }
    lines.join("\n")
}

fn build_git_system_context_content(info: &EnvInfo) -> String {
    let mut lines: Vec<String> = vec![GIT_SYSTEM_CONTEXT_PREFIX.to_string()];
    if let Some(branch) = info.git_branch.as_deref().filter(|b| !b.is_empty()) {
        lines.push(String::new());
        lines.push(format!("{CURRENT_BRANCH_LABEL}: {branch}"));
    }
    if let Some(branch) = info.git_main_branch.as_deref().filter(|b| !b.is_empty()) {
        lines.push(String::new());
        lines.push(format!("{MAIN_BRANCH_LABEL}: {branch}"));
    }
    if let Some(user) = info.git_user.as_deref().filter(|u| !u.is_empty()) {
        lines.push(String::new());
        lines.push(format!("{GIT_USER_LABEL}: {user}"));
    }
    lines.push(String::new());
    lines.push(format!("{STATUS_LABEL}:\n{}", format_git_status(info)));
    lines.push(String::new());
    lines.push(format!(
        "{RECENT_COMMITS_LABEL}:\n{}",
        format_recent_commits(info)
    ));
    lines.join("\n")
}

/// Whether the environment is a git repository: the explicit flag, else the status, else a
/// known branch.
pub fn is_env_info_git_repository(info: &EnvInfo) -> bool {
    info.is_git_repository
        .unwrap_or_else(|| match info.git_status {
            Some(status) => status != GitStatus::NotRepo,
            None => info.git_branch.as_deref().is_some_and(|b| !b.is_empty()),
        })
}

fn format_git_status(info: &EnvInfo) -> String {
    if let Some(lines) = info.git_status_lines.as_ref().filter(|l| !l.is_empty()) {
        return lines.join("\n");
    }
    match info.git_status {
        Some(GitStatus::Dirty) => DIRTY_GIT_STATUS.to_string(),
        Some(GitStatus::Clean) => CLEAN_GIT_STATUS.to_string(),
        _ => UNKNOWN_GIT_STATUS.to_string(),
    }
}

fn format_recent_commits(info: &EnvInfo) -> String {
    match info.recent_commits.as_ref().filter(|c| !c.is_empty()) {
        Some(commits) => commits.join("\n"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn env(cwd: &str) -> EnvInfo {
        EnvInfo {
            cwd: cwd.to_string(),
            platform: "linux".to_string(),
            shell: "zsh".to_string(),
            os_version: "linux 7.3.1-1-cachyos x64".to_string(),
            node_version: "v26".to_string(),
            is_git_repository: None,
            git_branch: None,
            git_main_branch: None,
            git_user: None,
            git_status: None,
            git_status_lines: None,
            recent_commits: None,
        }
    }

    #[test]
    fn the_environment_block_lists_the_facts_and_the_model() {
        let model = ContextModel {
            provider_id: "gpu-rack".to_string(),
            model_id: "m".to_string(),
        };
        let section = build_env_info_section(&env("/w"), Some(&model), &["/x".to_string()]);
        assert_eq!(
            section.content,
            "# Environment\nYou have been invoked in the following environment:\n- Primary working directory: /w\n- Additional directories:\n  - /x\n- Is a git repository: no\n- Platform: linux\n- Shell: zsh\n- OS Version: linux 7.3.1-1-cachyos x64\n- You are powered by the model named gpu-rack/m."
        );
        assert_eq!(build_git_system_context_section(&env("/w")), None);
    }

    #[test]
    fn a_repository_gets_the_git_snapshot() {
        let mut info = env("/w");
        info.git_branch = Some("main".to_string());
        info.git_status = Some(GitStatus::Clean);
        info.recent_commits = Some(vec!["abc first".to_string()]);
        assert!(is_env_info_git_repository(&info));
        let section = build_git_system_context_section(&info).unwrap();
        assert_eq!(
            section.content,
            format!(
                "{GIT_SYSTEM_CONTEXT_PREFIX}\n\nCurrent branch: main\n\nStatus:\n(clean)\n\nRecent commits:\nabc first"
            )
        );
        info.git_status = Some(GitStatus::NotRepo);
        assert!(!is_env_info_git_repository(&info));
    }
}
