//! Port of `packages/services/src/storage/domain/storageCatalog.ts` (221 lines).
//!
//! The catalogue of the storage: it maps a path below a data root to its category, to the key its
//! size is added up under, and to whether it may be cleaned. Pure functions, the only place that
//! knows this.
//!
//! The order of matching: the special cases of a root, the file rules (exact), the prefix rules
//! (the longest prefix first), then "other".
//!
//! Proven by the `storage-path` and `storage-category` rows of lanes/t26/group_two_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

use std::cmp::Reverse;
use std::sync::LazyLock;

use zc_regex::JsRegex;
use zc_shared::storage::{
    STORAGE_CATEGORY_IDS, StorageCategoryId, StorageCleanability, StorageRootId,
};

/// The root a path lies in, and whether the user has moved the data directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageCatalogContext {
    pub root_id: StorageRootId,
    pub has_custom_data_base_dir: bool,
}

/// What a path belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageClassification {
    pub category_id: StorageCategoryId,
    /// The key of the details below the category: the level under the path that the rule hit.
    pub entry_key: String,
}

/// A directory that a cleaning has to list. `recursive` false: its direct children alone (for the
/// file rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageCleanScope {
    pub prefix: &'static str,
    pub recursive: bool,
}

struct FileRule {
    category_id: StorageCategoryId,
    pattern: JsRegex,
    /// The key is the first so many segments of the path; the whole path without it.
    entry_key_segments: Option<usize>,
}

/// The file rules are asked in this order and the first that matches wins: backups and caches
/// stand before the general rule for the configuration.
static FILE_RULES: LazyLock<Vec<FileRule>> = LazyLock::new(|| {
    use StorageCategoryId::{
        Backups, Config, Logs, SessionStore, SubagentTranscripts, ToolOutputs,
    };
    let rules = [
        // The record of a subagent's run (one file can hold tens of megabytes), added up by the
        // directory of its session.
        (
            SubagentTranscripts,
            r"^cli\/agents\/[^/]+\/[^/]+\/transcript\.jsonl$",
            Some(3),
        ),
        (SessionStore, r"^v2\/[^/]+\.sqlite(?:-wal|-shm)?$", None),
        (SessionStore, r"^cli\/db\/db\.sqlite(?:-wal|-shm)?$", None),
        (
            ToolOutputs,
            r"^v2\/checkpoints\/(?:.+\/)?(?:pending|tmp)\/",
            None,
        ),
        (Backups, r"^cli\/db\/db\.sqlite\.[^/]+$", None),
        (Backups, r"^cli\/config\.json\.bak[^/]*$", None),
        (Backups, r"^v2\/[^/]+\.bak$", None),
        (Backups, r"^v2\/[^/]+\.backup\.json$", None),
        (
            Backups,
            r"^v2\/setting\.json\.(?:corrupt-|[^/]*backup)[^/]*$",
            None,
        ),
        (Backups, r"^v2\/config\.json\.pre-[^/]+$", None),
        (ToolOutputs, r"^v2\/coding-plan-cache\.json$", None),
        // The old cache of the bots is only shown here; no configuration is loaded for it and no
        // channel is started.
        (ToolOutputs, r"^v2\/bots-model-cache[^/]*\.json$", None),
        (Logs, r"^computer-use\/run\/[^/]+\.log$", None),
        (Config, r"^v2\/[^/]+\.json$", None),
        (Config, r"^cli\/config\.json$", None),
        (Config, r"^agents\/[^/]+\.md$", None),
        (Config, r"^AGENTS\.md$", None),
    ];
    rules
        .into_iter()
        .map(|(category_id, pattern, entry_key_segments)| FileRule {
            category_id,
            pattern: JsRegex::new(pattern, "").expect("the pattern of a file rule is valid"),
            entry_key_segments,
        })
        .collect()
});

/// The prefix rules: directories below the root; the longest that a path lies in wins.
fn prefix_rules(category_id: StorageCategoryId) -> &'static [&'static str] {
    match category_id {
        StorageCategoryId::SessionStore => {
            &["v2/sessions", "v2/session-bindings", "v2/checkpoints"]
        }
        // A transcript.jsonl is taken by the file rule above; the rest of cli/agents belongs to
        // the tool outputs.
        StorageCategoryId::SubagentTranscripts | StorageCategoryId::Other => &[],
        StorageCategoryId::ToolOutputs => &[
            "cli/artifacts",
            "cli/agents",
            "cli/sessions",
            "cli/exec",
            "cli/image-cache",
            "cli/pdf-cache",
            "clipboard",
            "git-checkpoint-index",
            "editor-icon",
            "tmp",
            "cache",
        ],
        StorageCategoryId::ModelTrajectory => &["cli/debug", "cli/rollout"],
        StorageCategoryId::DevTraces => &[
            "v2/dev",
            "v2/acp-traffic-proxy",
            "v2/acp-stream-diagnostics",
        ],
        StorageCategoryId::Logs => &[
            "v2/logs",
            "cli/log",
            "logs",
            "v2/crash",
            "v2/perf",
            "feedback/logs",
        ],
        StorageCategoryId::Backups => &[
            "backup",
            "v2/backup",
            "v2/migrations",
            "cli/db/backup",
            "cli/db/backups",
        ],
        StorageCategoryId::Exports => &["export-log", "export-log-stage", "feedback"],
        // cli/plugins as a whole, its cache too, may not be cleaned: it belongs to the runtimes.
        StorageCategoryId::Runtimes => &[
            "agents",
            "bundled-agents",
            "lite",
            "computer-use",
            "cli/plugins",
        ],
        StorageCategoryId::Config => &[
            "v2/agent-config",
            "v2/bots-runtime-locks",
            "v2/bot-attachments",
            "v2/certs",
            "v2/acp-auth",
            "v2/acp-config",
            "v2/provider",
            "cli/models",
            "cli/memories",
            "cli/workflows",
            "security",
            "commands",
            "skills",
            "workflows",
            "workspace",
            "mailbox",
            "server",
            "controller",
            "launcher",
            "dev-signing",
            "cua-helper-dev-identity",
            "perf-task-manifests",
            "plugin-workspace",
            "projects",
        ],
    }
}

static PREFIX_INDEX: LazyLock<Vec<(&'static str, StorageCategoryId)>> = LazyLock::new(|| {
    let mut index: Vec<_> = STORAGE_CATEGORY_IDS
        .into_iter()
        .flat_map(|id| prefix_rules(id).iter().map(move |prefix| (*prefix, id)))
        .collect();
    index.sort_by_key(|(prefix, _)| Reverse(prefix.len()));
    index
});

/// The files that no category may delete: those the program starts from, credentials, the
/// credentials of the helper's broker, the switch of the diagnostics, the site of a live crash.
const PROTECTED_BASENAMES: [&str; 6] = [
    "setting.json",
    "setting.json.lock",
    "credentials.json",
    ".credentials.json",
    ".tokens",
    "zcode-stdio-tap.json",
];
const PROTECTED_PREFIXES: [&str; 1] = ["v2/crash/live"];

/// `relative_path` with `/` as its only separator and none at its ends.
pub fn normalize_storage_relative_path(relative_path: &str) -> String {
    relative_path
        .replace('\\', "/")
        .trim_matches('/')
        .to_string()
}

/// The part of `path` below `prefix`, without the separator; empty for the prefix itself.
fn below_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(prefix)?;
    if rest.is_empty() {
        Some(rest)
    } else {
        rest.strip_prefix('/')
    }
}

/// The text before the first `/`, or all of it.
fn first_segment(path: &str) -> &str {
    path.split_once('/').map_or(path, |(first, _)| first)
}

/// The category of a path and the key of its entry.
pub fn classify_storage_path(
    raw_path: &str,
    context: &StorageCatalogContext,
) -> StorageClassification {
    let path = normalize_storage_relative_path(raw_path);
    let classified = |category_id, entry_key: &str| StorageClassification {
        category_id,
        entry_key: entry_key.to_string(),
    };
    // With a data directory of the user's own, the v2 of the home root is the old copy that the
    // move left behind: all of it is "other", and no cleaning is offered.
    if context.root_id == StorageRootId::Home
        && context.has_custom_data_base_dir
        && below_prefix(&path, "v2").is_some()
    {
        return classified(StorageCategoryId::Other, "v2");
    }
    // agent/ is left from the time of ACP; nothing writes it any more.
    if below_prefix(&path, "agent").is_some() {
        return classified(StorageCategoryId::Other, "agent");
    }
    if let Some(rule) = FILE_RULES.iter().find(|rule| rule.pattern.is_match(&path)) {
        let segments = rule.entry_key_segments.unwrap_or(usize::MAX);
        let key: Vec<&str> = path.split('/').take(segments).collect();
        return classified(rule.category_id, &key.join("/"));
    }
    for (prefix, category_id) in PREFIX_INDEX.iter() {
        if let Some(rest) = below_prefix(&path, prefix) {
            let next = first_segment(rest);
            return if next.is_empty() {
                classified(*category_id, prefix)
            } else {
                classified(*category_id, &format!("{prefix}/{next}"))
            };
        }
    }
    classified(StorageCategoryId::Other, first_segment(&path))
}

/// Whether a category may be cleaned, and whether the user is asked first.
pub fn get_storage_category_cleanability(category_id: StorageCategoryId) -> StorageCleanability {
    match category_id {
        // Of the subagents only transcript.jsonl may go; their other outputs and the passing
        // caches may not be deleted yet.
        StorageCategoryId::SubagentTranscripts
        | StorageCategoryId::ModelTrajectory
        | StorageCategoryId::DevTraces
        | StorageCategoryId::Logs
        | StorageCategoryId::Exports => StorageCleanability::Safe,
        StorageCategoryId::Backups => StorageCleanability::Confirm,
        StorageCategoryId::SessionStore
        | StorageCategoryId::ToolOutputs
        | StorageCategoryId::Runtimes
        | StorageCategoryId::Config
        | StorageCategoryId::Other => StorageCleanability::None,
    }
}

/// Whether a path may never be deleted, whatever its category.
pub fn is_protected_storage_path(raw_path: &str) -> bool {
    let path = normalize_storage_relative_path(raw_path);
    let basename = path.rsplit_once('/').map_or(&*path, |(_, last)| last);
    PROTECTED_BASENAMES.contains(&basename)
        || PROTECTED_PREFIXES
            .iter()
            .any(|prefix| below_prefix(&path, prefix).is_some())
}

/// The directories of the file rules: a cleaning lists them without going deeper.
fn file_rule_scopes(category_id: StorageCategoryId) -> &'static [&'static str] {
    match category_id {
        StorageCategoryId::Backups => &["cli/db", "cli", "v2"],
        StorageCategoryId::Logs => &["computer-use/run"],
        _ => &[],
    }
}

/// The categories that have file rules alone and must be listed to the bottom: of what is found,
/// only the paths that a file rule classifies so are left.
fn recursive_file_rule_scopes(category_id: StorageCategoryId) -> &'static [&'static str] {
    match category_id {
        StorageCategoryId::SubagentTranscripts => &["cli/agents"],
        _ => &[],
    }
}

/// The directories a cleaning of the category lists; none for one that may not be cleaned.
pub fn get_storage_clean_scopes(category_id: StorageCategoryId) -> Vec<StorageCleanScope> {
    if get_storage_category_cleanability(category_id) == StorageCleanability::None {
        return Vec::new();
    }
    let scopes = |prefixes: &'static [&'static str], recursive| {
        prefixes
            .iter()
            .map(move |prefix| StorageCleanScope { prefix, recursive })
    };
    scopes(prefix_rules(category_id), true)
        .chain(scopes(recursive_file_rule_scopes(category_id), true))
        .chain(scopes(file_rule_scopes(category_id), false))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_two_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// The contexts of the three classes of a `storage-path` row, in its order.
    const CONTEXTS: [StorageCatalogContext; 3] = [
        StorageCatalogContext {
            root_id: StorageRootId::Home,
            has_custom_data_base_dir: false,
        },
        StorageCatalogContext {
            root_id: StorageRootId::Home,
            has_custom_data_base_dir: true,
        },
        StorageCatalogContext {
            root_id: StorageRootId::DataBaseDir,
            has_custom_data_base_dir: true,
        },
    ];

    #[test]
    fn every_recorded_path_is_classified_as_by_the_original() {
        let rows = rows("storage-path");
        assert_eq!(rows.len(), 186);
        let mut wrong = Vec::new();
        for row in &rows {
            let path = row["path"].as_str().expect("a path");
            let classes = CONTEXTS.map(|context| {
                let class = classify_storage_path(path, &context);
                json!([class.category_id, class.entry_key])
            });
            let got = json!([
                normalize_storage_relative_path(path),
                is_protected_storage_path(path),
                classes
            ]);
            if got != json!([row["normalized"], row["protected"], row["classes"]]) {
                wrong.push(format!("{row}: {got}"));
            }
        }
        let first = wrong.first();
        assert!(
            wrong.is_empty(),
            "{} wrong, the first: {first:?}",
            wrong.len()
        );
    }

    #[test]
    fn every_category_is_cleaned_as_by_the_original() {
        let rows = rows("storage-category");
        assert_eq!(rows.len(), STORAGE_CATEGORY_IDS.len());
        for row in rows {
            let id: StorageCategoryId =
                serde_json::from_value(row["id"].clone()).expect("a category");
            let scopes: Vec<Value> = get_storage_clean_scopes(id)
                .iter()
                .map(|scope| json!({ "prefix": scope.prefix, "recursive": scope.recursive }))
                .collect();
            assert_eq!(
                json!(get_storage_category_cleanability(id)),
                row["cleanability"]
            );
            assert_eq!(json!(scopes), row["scopes"]);
        }
    }
}
