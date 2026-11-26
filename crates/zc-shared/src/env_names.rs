//! Port of `packages/shared/src/env-names.ts`: the compatibility layer of the P1a renaming of
//! external environment variables (`ZCODE_` to `ZCODIUM_`).
//!
//! The list is in docs/specs/p1a-external-env-renames.md; it covers only external variables
//! that users / CI / docs / installers really set. The other ~330 internal `ZCODE_*` variables
//! passed between processes are outside this layer (handled when P2 becomes independently
//! maintained).
//!
//! `RENAMED_EXTERNAL_ENV_KEYS` (an `as const` object used as a lookup table) is an ordered
//! array of `(legacy, new)` pairs; `console.warn` is a line on stderr.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use zc_json::number::is_js_whitespace;

use crate::runtime_env::EnvRecord;

fn renamed(legacy_name: &str) -> Option<&'static str> {
    RENAMED_EXTERNAL_ENV_KEYS
        .iter()
        .find(|(legacy, _)| *legacy == legacy_name)
        .map(|(_, new_name)| *new_name)
}

fn non_blank(env: &EnvRecord, name: &str) -> Option<String> {
    env.get(name)
        .map(|value| value.trim_matches(is_js_whitespace))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Reads a renamed variable: the new `ZCODIUM_` name first, the old `ZCODE_` name as the
/// fallback (deprecation period).
pub fn read_external_env_var(env: &EnvRecord, legacy_name: &str) -> Option<String> {
    let Some(new_name) = renamed(legacy_name) else {
        return non_blank(env, legacy_name);
    };
    if let Some(new_value) = non_blank(env, new_name) {
        return Some(new_value);
    }
    let legacy_value = non_blank(env, legacy_name)?;
    emit_legacy_env_deprecation(legacy_name, new_name);
    Some(legacy_value)
}

/// Writes the new and the old name: covers mixed deployments of new and old binaries (an old
/// agent on an SSH remote still reads the old name). `None` removes both.
pub fn write_external_env_var(env: &mut EnvRecord, legacy_name: &str, value: Option<&str>) {
    let new_name = renamed(legacy_name);
    match value {
        None => {
            if let Some(new_name) = new_name {
                env.remove(new_name);
            }
            env.remove(legacy_name);
        }
        Some(value) => {
            if let Some(new_name) = new_name {
                env.insert(new_name.to_owned(), value.to_owned());
            }
            env.insert(legacy_name.to_owned(), value.to_owned());
        }
    }
}

fn warned_legacy_env_keys() -> &'static Mutex<HashSet<String>> {
    static WARNED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    WARNED.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Warns once per process that `legacy_name` was renamed to `new_name`.
pub fn emit_legacy_env_deprecation(legacy_name: &str, new_name: &str) {
    let first = warned_legacy_env_keys()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(legacy_name.to_owned());
    if !first {
        return;
    }
    // Early paths without a unified logger (before bootstrap) may print as well; deduplicated
    // per process.
    eprintln!(
        "[env] \u{73af}\u{5883}\u{53d8}\u{91cf} {legacy_name} \u{5df2}\u{66f4}\u{540d}\u{4e3a} {new_name}\u{ff0c}\u{65e7}\u{540d}\u{672c}\u{7248}\u{672c}\u{4ecd}\u{517c}\u{5bb9}\u{ff0c}\u{8bf7}\u{5c3d}\u{5feb}\u{8fc1}\u{79fb}"
    );
}

/// The renamed external variables: `(legacy name, new name)`, in the TypeScript key order.
pub const RENAMED_EXTERNAL_ENV_KEYS: [(&str, &str); 17] = [
    ("ZCODE_DATA_BASE_DIR", "ZCODIUM_DATA_BASE_DIR"),
    ("ZCODE_BASE_URL", "ZCODIUM_BASE_URL"),
    ("ZCODE_CDN_BASE_URL", "ZCODIUM_CDN_BASE_URL"),
    ("ZCODE_DEPS_BASE_URL", "ZCODIUM_DEPS_BASE_URL"),
    ("ZCODE_DIST_BASE_URL", "ZCODIUM_DIST_BASE_URL"),
    (
        "ZCODE_REMOTE_ASSET_CDN_BASE_URL",
        "ZCODIUM_REMOTE_ASSET_CDN_BASE_URL",
    ),
    (
        "ZCODE_CONVERSATION_SHARE_WEB_URL",
        "ZCODIUM_CONVERSATION_SHARE_WEB_URL",
    ),
    (
        "ZCODE_BUILTIN_PROVIDER_CONFIG_FILE",
        "ZCODIUM_BUILTIN_PROVIDER_CONFIG_FILE",
    ),
    (
        "ZCODE_PERSONAL_PROVIDER_CONFIG_FILE",
        "ZCODIUM_PERSONAL_PROVIDER_CONFIG_FILE",
    ),
    ("ZCODE_STORAGE_DIR", "ZCODIUM_STORAGE_DIR"),
    ("ZCODE_SERVER_WORKSPACE", "ZCODIUM_SERVER_WORKSPACE"),
    ("ZCODE_SERVER_AUTH_TOKEN", "ZCODIUM_SERVER_AUTH_TOKEN"),
    ("ZCODE_PROJECT_DIR", "ZCODIUM_PROJECT_DIR"),
    ("ZCODE_DIST_HOME", "ZCODIUM_DIST_HOME"),
    ("ZCODE_DIST_BIN_DIR", "ZCODIUM_DIST_BIN_DIR"),
    ("ZCODE_PLUGIN_ROOT", "ZCODIUM_PLUGIN_ROOT"),
    ("ZCODE_PLUGIN_DATA", "ZCODIUM_PLUGIN_DATA"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> EnvRecord {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    // From test/env-names.test.ts.
    #[test]
    fn read_prefers_the_new_name() {
        let both = env(&[
            ("ZCODIUM_DATA_BASE_DIR", "/new"),
            ("ZCODE_DATA_BASE_DIR", "/legacy"),
        ]);
        assert_eq!(
            read_external_env_var(&both, "ZCODE_DATA_BASE_DIR").as_deref(),
            Some("/new")
        );
        let only_legacy = env(&[("ZCODE_DATA_BASE_DIR", "/legacy")]);
        assert_eq!(
            read_external_env_var(&only_legacy, "ZCODE_DATA_BASE_DIR").as_deref(),
            Some("/legacy")
        );
        assert_eq!(
            read_external_env_var(&env(&[]), "ZCODE_DATA_BASE_DIR"),
            None
        );
    }

    #[test]
    fn write_sets_and_removes_both_names() {
        let mut record = EnvRecord::new();
        write_external_env_var(&mut record, "ZCODE_DATA_BASE_DIR", Some("/isolated"));
        assert_eq!(
            record.get("ZCODIUM_DATA_BASE_DIR").map(String::as_str),
            Some("/isolated")
        );
        assert_eq!(
            record.get("ZCODE_DATA_BASE_DIR").map(String::as_str),
            Some("/isolated")
        );
        write_external_env_var(&mut record, "ZCODE_DATA_BASE_DIR", None);
        assert!(record.is_empty());
    }

    #[test]
    fn unlisted_variables_are_read_directly() {
        let record = env(&[("ZCODE_INTERNAL_ONLY", "/x")]);
        assert_eq!(
            read_external_env_var(&record, "ZCODE_INTERNAL_ONLY").as_deref(),
            Some("/x")
        );
    }
}
