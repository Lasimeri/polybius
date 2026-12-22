//! Port of `apps/zcode-cli/packages/cli/src/resume.ts` (30 lines): which session a command
//! continues.

use std::sync::Arc;

use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
use zc_bootstrap::sessions::{SessionListOptions, resolve_latest_session};

use crate::cli_types::{CliResumeRequest, RunDependencies};
use crate::env::CliEnv;

/// `resolveLatestSession({ directory, env })`: the id of the newest session of the directory.
pub type ResolveLatestSession =
    Arc<dyn Fn(&str, &CliEnv) -> Result<Option<String>, String> + Send + Sync>;

/// `resolveResumeSession(request, workingDirectory, env, deps)`: the session id to continue;
/// `None` starts a new session.
pub fn resolve_resume_session(
    request: &CliResumeRequest,
    working_directory: &str,
    env: &CliEnv,
    deps: &RunDependencies,
) -> Result<Option<String>, String> {
    if let Some(id) = request
        .resume_session_id
        .as_ref()
        .filter(|id| !id.is_empty())
    {
        return Ok(Some(id.clone()));
    }
    if !request.continue_session {
        return Ok(None);
    }
    let latest = match &deps.resolve_latest_session {
        Some(resolve_latest) => resolve_latest(working_directory, env)?,
        None => resolve_latest_of_store(working_directory, env, &deps.home)?,
    };
    latest
        .map(Some)
        .ok_or_else(|| format!("No resumable session found for {working_directory}"))
}

/// The bootstrap module's `resolveLatestSession`, whose configuration is `createConfig({ env })`.
fn resolve_latest_of_store(
    directory: &str,
    env: &CliEnv,
    home: &str,
) -> Result<Option<String>, String> {
    let config_result = create_config(&ConfigFactoryOptions {
        env: env
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
        home: home.to_string(),
        ..ConfigFactoryOptions::default()
    });
    let latest = resolve_latest_session(&SessionListOptions {
        directory: Some(directory.to_string()),
        session_store: None,
        config_result: &config_result,
        home,
        limit: None,
    })?;
    Ok(latest.map(|session| session.id.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Expected values read from the source; `--resume` and `-c` end to end are recorded in
    /// lanes/t23/headless_probe.out.
    #[test]
    fn an_id_wins_and_continue_asks_for_the_latest() {
        let resolve = |id: Option<&str>, continue_session: bool, latest: Option<&str>| {
            let latest = latest.map(str::to_string);
            let deps = RunDependencies {
                resolve_latest_session: Some(Arc::new(move |_, _| Ok(latest.clone()))),
                ..RunDependencies::default()
            };
            let request = CliResumeRequest {
                continue_session,
                resume_session_id: id.map(str::to_string),
            };
            resolve_resume_session(&request, "/w", &CliEnv::new(), &deps)
        };
        assert_eq!(resolve(None, false, Some("s")), Ok(None));
        assert_eq!(resolve(Some("x"), false, None), Ok(Some("x".to_string())));
        assert_eq!(resolve(None, true, Some("s")), Ok(Some("s".to_string())));
        assert_eq!(
            resolve(None, true, None),
            Err("No resumable session found for /w".to_string())
        );
    }
}
