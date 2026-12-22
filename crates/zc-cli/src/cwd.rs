//! Port of `apps/zcode-cli/packages/cli/src/cwd.ts` (34 lines): the `--cwd` option.

use std::path::Path;

const CWD_OPTION_LABEL: &str = "--cwd";

/// `ResolveCliCwdOptions`.
pub struct ResolveCliCwdOptions<'a> {
    /// `cwd()`: the process working directory.
    pub cwd: &'a dyn Fn() -> String,
    /// `requestedCwd`: the value of `--cwd`.
    pub requested_cwd: Option<&'a str>,
}

/// `path.resolve(base, path)` for absolute or relative `path` (`.` and `..` collapsed).
pub fn resolve_path(base: &str, path: &str) -> String {
    let joined = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("{base}/{path}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

/// `resolveCliCwd(options)`: the working directory of the command.
pub fn resolve_cli_cwd(options: &ResolveCliCwdOptions<'_>) -> Result<String, String> {
    let base_directory = (options.cwd)();
    let Some(requested) = options.requested_cwd else {
        return Ok(base_directory);
    };
    if requested.is_empty() {
        return Err(format!("{CWD_OPTION_LABEL} requires a non-empty path."));
    }
    let working_directory = resolve_path(&base_directory, requested);
    let metadata = std::fs::metadata(Path::new(&working_directory))
        .map_err(|_| format!("{CWD_OPTION_LABEL} path is not accessible: {working_directory}"))?;
    if !metadata.is_dir() {
        return Err(format!(
            "{CWD_OPTION_LABEL} must point to a directory: {working_directory}"
        ));
    }
    Ok(working_directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_requested_directory_is_resolved_and_checked() {
        let base = || "/".to_string();
        let resolve = |requested: Option<&str>| {
            resolve_cli_cwd(&ResolveCliCwdOptions {
                cwd: &base,
                requested_cwd: requested,
            })
        };
        assert_eq!(resolve(None), Ok("/".to_string()));
        assert_eq!(resolve(Some("usr/../usr")), Ok("/usr".to_string()));
        assert_eq!(
            resolve(Some("")),
            Err("--cwd requires a non-empty path.".to_string())
        );
        assert_eq!(
            resolve(Some("/proc/self/status")),
            Err("--cwd must point to a directory: /proc/self/status".to_string())
        );
        assert_eq!(
            resolve(Some("no-such-dir-t23")),
            Err("--cwd path is not accessible: /no-such-dir-t23".to_string())
        );
    }
}
