//! Port of `apps/zcode-cli/packages/bootstrap/src/slash-command-surface.ts` (31 lines): the
//! names a custom command may not take.

use zc_json::number::is_js_whitespace;
use zc_shared::zcode_slash_command_help::BUILTIN_ZCODE_SLASH_COMMAND_HELP_ENTRIES;

/// The built-in commands the app's `/` panel and plus menu show, in this order (the interface
/// keeps no list of its own). `workflow` follows `goal`: both start a piece of work; it is
/// behind the rollout gate and is taken out by `zcode_protocol/slash_commands.rs`.
pub const APP_PROTOCOL_VISIBLE_BUILTIN_SLASH_COMMAND_NAMES: [&str; 4] =
    ["goal", "workflow", "compact", "init"];

/// Plan is a local action of the composer; its name stays reserved so that no custom command
/// takes the entry over.
const EXTRA_RESERVED_SLASH_COMMAND_NAMES: [&str; 2] = ["compress", "plan"];

/// `normalizeZCodeSlashCommandName(name)`.
pub fn normalize_zcode_slash_command_name(name: &str) -> String {
    name.trim_matches(is_js_whitespace)
        .trim_start_matches('/')
        .to_lowercase()
}

/// `isReservedZCodeSlashCommandName(name)`.
pub fn is_reserved_zcode_slash_command_name(name: &str) -> bool {
    let name = normalize_zcode_slash_command_name(name);
    EXTRA_RESERVED_SLASH_COMMAND_NAMES.contains(&name.as_str())
        || BUILTIN_ZCODE_SLASH_COMMAND_HELP_ENTRIES
            .iter()
            .any(|entry| {
                entry.name == name
                    || entry
                        .aliases
                        .is_some_and(|aliases| aliases.contains(&name.as_str()))
            })
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Every `reserved` row of lanes/t23/leaves_probe.out.
    #[test]
    fn names_are_reserved_as_recorded() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/leaves_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            if row[0] != "reserved" {
                continue;
            }
            rows += 1;
            let name = row[1].as_str().expect("a name");
            assert_eq!(
                Some(is_reserved_zcode_slash_command_name(name)),
                row[2].as_bool(),
                "row {line}"
            );
        }
        assert_eq!(rows, 33);
    }
}
