//! Port of `apps/zcode-cli/packages/adapters/src/plugins/github-archive-source.ts`: a public GitHub
//! repository as a plugin source without git, through the archive GitHub makes of it.
//!
//! `GitHubArchiveRequiresGitError` is `PluginErrorKind::GitHubArchiveRequiresGit`. The two hosts
//! (github.com, api.github.com) are the original's; the client and the directory for temporary
//! files can be given as in `zip_source.rs`.
//!
//! Deviation: the `User-Agent` GitHub sees is this program's own, `polybius-plugin-installer`
//! (the original sends `ZCode-Plugin-Installer`); this program does not present itself to an
//! outside service under the original's name. RECORDED DEVIATION: the refusal of an address names it
//! through `address_for_message`, without user name, password and the content of its query.

use std::sync::{Arc, OnceLock};

use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_json::number::is_js_whitespace;
use zc_net::url::{Url, address_for_message, encode_uri_component};
use zc_regex::JsRegex;
use zc_rt::CancelToken;

use super::helpers::{
    append_plugin_source_cleanup_error, cleanup_plugin_source_best_effort, directory_exists,
    file_exists, read_directory, read_text, resolve_inside,
};
use super::source_errors::{PluginError, PluginErrorKind};
use super::zip_source::{
    ResolveHttpZipSourceInput, ResolvedZipPluginSourceRoot, resolve_http_zip_source,
};
use crate::skills::roots::{dirname, join, resolve_path};

/// A repository on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicGitHubRepository {
    /// The owner.
    pub owner: String,
    /// The name.
    pub repo: String,
}

/// What [`resolve_github_archive_source`] fetches.
#[derive(Clone, Default)]
pub struct ResolveGitHubArchiveSourceInput {
    /// The plugin's directory in the repository.
    pub path: Option<String>,
    /// The branch, tag or commit.
    pub pin: Option<String>,
    /// The repository's address.
    pub url: String,
    /// The HTTP client.
    pub client: Option<Arc<dyn HttpClientPort>>,
    /// The directory for temporary files.
    pub temp_dir: Option<String>,
}

fn requires_git(reason: impl Into<String>) -> PluginError {
    let reason = reason.into();
    let message = format!("GitHub Archive requires system Git fallback: {reason}");
    PluginError::of_kind(
        PluginErrorKind::GitHubArchiveRequiresGit { reason },
        message,
    )
}

/// The repository of `https://github.com/<owner>/<repo>[.git]`; `None` for every other address.
pub fn parse_public_github_repository_url(value: &str) -> Option<PublicGitHubRepository> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https"
        || !["github.com", "www.github.com"].contains(&url.hostname())
        || !url.username().is_empty()
        || !url.password().is_empty()
        || !url.search().is_empty()
        || !url.hash().is_empty()
    {
        return None;
    }
    let segments: Vec<&str> = url
        .pathname()
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let [owner, repo] = segments[..] else {
        return None;
    };
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let valid = |segment: &str| {
        !segment.is_empty()
            && segment != "."
            && segment != ".."
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
    };
    (valid(owner) && valid(repo)).then(|| PublicGitHubRepository {
        owner: owner.to_string(),
        repo: repo.to_string(),
    })
}

/// The address of a repository's archive.
pub fn build_github_archive_url(repository: &PublicGitHubRepository, pin: Option<&str>) -> String {
    let normalized_pin = pin
        .map(|pin| pin.trim_matches(is_js_whitespace))
        .filter(|pin| !pin.is_empty())
        .unwrap_or("HEAD");
    format!(
        "https://api.github.com/repos/{}/{}/zipball/{}",
        repository.owner,
        repository.repo,
        encode_uri_component(normalized_pin)
    )
}

/// Fetches and extracts the archive of a repository. An archive that cannot stand for the
/// repository (submodules, Git LFS) is an error that asks for git.
pub fn resolve_github_archive_source(
    input: &ResolveGitHubArchiveSourceInput,
    cancel: &CancelToken,
) -> Result<ResolvedZipPluginSourceRoot, PluginError> {
    let Some(repository) = parse_public_github_repository_url(&input.url) else {
        return Err(requires_git(format!(
            "source is not a public GitHub HTTPS repository: {}",
            address_for_message(&input.url)
        )));
    };
    let header = |name: &str, value: &str| (name.to_string(), value.to_string());
    let resolved = resolve_http_zip_source(
        &ResolveHttpZipSourceInput {
            headers: Some(vec![
                header("Accept", "application/vnd.github+json"),
                header("User-Agent", "polybius-plugin-installer"),
            ]),
            require_single_root: true,
            strip_root: Some(true),
            url: build_github_archive_url(&repository, input.pin.as_deref()),
            client: input.client.clone(),
            temp_dir: input.temp_dir.clone(),
            ..ResolveHttpZipSourceInput::default()
        },
        cancel,
    )?;
    match select_plugin_path(&resolved.path, input.path.as_deref()) {
        Ok(path) => Ok(resolved.with_path(path)),
        Err(error) => {
            let cleanup_error = cleanup_plugin_source_best_effort(|| resolved.cleanup());
            Err(append_plugin_source_cleanup_error(
                error,
                cleanup_error.as_ref(),
            ))
        }
    }
}

fn select_plugin_path(repository_root: &str, path: Option<&str>) -> Result<String, PluginError> {
    let selected_path = match path.filter(|path| !path.is_empty()) {
        Some(path) => resolve_inside(repository_root, path)
            .filter(|subdir| directory_exists(subdir))
            .ok_or_else(|| {
                PluginError::new(format!("Plugin source subdirectory does not exist: {path}"))
            })?,
        None => repository_root.to_string(),
    };
    match detect_required_git_semantics(repository_root, &selected_path)? {
        Some(reason) => Err(requires_git(reason)),
        None => Ok(selected_path),
    }
}

/// Whether git should be tried after this error of the archive.
pub fn should_fallback_github_archive_to_git(error: &PluginError) -> bool {
    let message = error.message.to_lowercase();
    matches!(
        error.kind,
        PluginErrorKind::GitHubArchiveRequiresGit { .. }
            | PluginErrorKind::ZipDownload {
                status: Some(401 | 403 | 404),
                ..
            }
    ) || message.contains("plugin zip entry symlinks are not supported")
        || message.contains("unsupported plugin zip entry type")
}

/// An archive has neither submodules nor LFS objects. A pointer file installed as a plugin would
/// look like a success and miss its files at run time, so such a repository goes back to git.
fn detect_required_git_semantics(
    repository_root: &str,
    selected_root: &str,
) -> Result<Option<&'static str>, PluginError> {
    if file_exists(&join(repository_root, ".gitmodules")) {
        return Ok(Some("repository declares Git submodules"));
    }
    let whole = selected_root == repository_root;
    if directory_declares_git_lfs(repository_root, whole)? {
        return Ok(Some("repository declares Git LFS filters"));
    }
    if !whole {
        // Attributes are inherited from the root down to the file, so the directories between
        // the root and the plugin count too.
        if ancestor_directories_declare_git_lfs(repository_root, selected_root)? {
            return Ok(Some("selected plugin path inherits Git LFS filters"));
        }
        if directory_declares_git_lfs(selected_root, true)? {
            return Ok(Some("selected plugin path declares Git LFS filters"));
        }
    }
    Ok(None)
}

fn ancestor_directories_declare_git_lfs(
    repository_root: &str,
    selected_root: &str,
) -> Result<bool, PluginError> {
    let repository_root = resolve_path("", repository_root);
    let mut current = dirname(&resolve_path("", selected_root));
    while current != repository_root {
        if directory_declares_git_lfs(&current, false)? {
            return Ok(true);
        }
        let parent = dirname(&current);
        if parent == current {
            break;
        }
        current = parent;
    }
    Ok(false)
}

fn directory_declares_git_lfs(root_path: &str, recursive: bool) -> Result<bool, PluginError> {
    static LFS_FILTER: OnceLock<JsRegex> = OnceLock::new();
    let lfs_filter = LFS_FILTER.get_or_init(|| {
        JsRegex::new(r"(?:^|\s)filter=lfs(?:\s|$)", "mu").expect("the LFS pattern is valid")
    });
    let attributes_path = join(root_path, ".gitattributes");
    if file_exists(&attributes_path) && lfs_filter.is_match(&read_text(&attributes_path)?) {
        return Ok(true);
    }
    if !recursive {
        return Ok(false);
    }
    for (name, file_type) in read_directory(root_path)? {
        if file_type.is_dir() && directory_declares_git_lfs(&join(root_path, &name), true)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugins::helpers::probe::{RecordedClient, SourcesCase, rows};

    #[test]
    fn repositories_become_archives_as_in_the_original() {
        for (input, expected) in rows("parsePublicGitHubRepositoryUrl", 21) {
            let repository = parse_public_github_repository_url(input.as_str().expect("a text"))
                .map(|repository| json!({ "owner": repository.owner, "repo": repository.repo }));
            assert_eq!(json!(repository), expected, "{input}");
        }
        let repository = PublicGitHubRepository {
            owner: "o".to_string(),
            repo: "r".to_string(),
        };
        for (input, expected) in rows("buildGitHubArchiveUrl", 7) {
            let url = build_github_archive_url(&repository, input.as_str());
            assert_eq!(json!(url), expected, "{input}");
        }
        for case in SourcesCase::all("github", 22) {
            let client = Arc::new(RecordedClient::new(&case.row["answers"]));
            let text = |key: &str| case.row["input"][key].as_str().map(str::to_string);
            let input = ResolveGitHubArchiveSourceInput {
                path: text("path"),
                pin: text("pin"),
                url: text("url").expect("an address"),
                client: Some(client.clone()),
                temp_dir: Some(case.path("")),
            };
            let resolved = resolve_github_archive_source(&input, &CancelToken::new());
            case.assert_source(resolved, &client);
        }
    }

    #[test]
    fn the_refusal_of_a_repository_names_no_password_and_no_query() {
        let input = ResolveGitHubArchiveSourceInput {
            path: None,
            pin: None,
            url: "https://invented-user:invented-password@h.test/o/r?key=invented-query".into(),
            client: None,
            temp_dir: None,
        };
        let error =
            resolve_github_archive_source(&input, &CancelToken::new()).expect_err("refused");
        // The debug text holds the message and the reason of the kind.
        let text = format!("{error:?}");
        let leaks: Vec<&str> = [
            ("invented-user", "the user name"),
            ("invented-password", "the password"),
            ("invented-query", "the content of the query"),
        ]
        .into_iter()
        .filter(|(word, _)| text.contains(word))
        .map(|(_, what)| what)
        .collect();
        assert!(leaks.is_empty(), "the text holds {leaks:?}");
        assert!(
            error
                .message
                .contains("HTTPS repository: https://h.test/o/r?..."),
            "the text does not name the cut address"
        );
    }

    #[test]
    fn git_is_tried_after_the_same_errors_as_in_the_original() {
        for (input, expected) in rows("requiresGitMessage", 1) {
            let error = requires_git(input.as_str().expect("a reason"));
            assert_eq!(json!(error.message), expected);
        }
        for (input, expected) in rows("shouldFallback", 11) {
            let error = match input[0].as_str() {
                None => requires_git("because"),
                Some("download") => PluginError::of_kind(
                    PluginErrorKind::ZipDownload {
                        status: input[1].as_u64().and_then(|code| u16::try_from(code).ok()),
                        url: "u".to_string(),
                    },
                    "m",
                ),
                Some(_) => PluginError::new(input[1].as_str().expect("a message")),
            };
            let fallback = should_fallback_github_archive_to_git(&error);
            assert_eq!(json!(fallback), expected, "{input}");
        }
    }
}
