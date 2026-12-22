//! Port of `apps/zcode-cli/packages/cli/src/process-name.ts` (12 lines).
//!
//! Differences from the TypeScript: the names are this program's (the original's are `zcodium`
//! and `zcode-cli`), and the process title is the kernel's name of the process
//! (`/proc/self/comm`, at most 15 bytes) where node writes `process.title`; a system without
//! that file keeps its name.

/// `CLI_COMMAND_NAME`.
pub const CLI_COMMAND_NAME: &str = "polybius";
/// `CLI_PROCESS_NAME`.
pub const CLI_PROCESS_NAME: &str = "polybius-cli";

/// `setCliProcessTitle(target)`: `set_title` is the assignment to `target.title`.
pub fn set_cli_process_title(set_title: impl FnOnce(&str)) {
    set_title(CLI_PROCESS_NAME);
}

/// The `process.title = title` of the running process.
pub fn set_process_title(title: &str) {
    // A name that cannot be set is not a failure: node ignores it as well.
    let _ = std::fs::write("/proc/self/comm", title);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_is_the_process_name() {
        let mut title = String::new();
        set_cli_process_title(|name| title = name.to_string());
        assert_eq!(title, CLI_PROCESS_NAME);
        assert!(CLI_PROCESS_NAME.len() <= 15);
    }
}
