//! Port of `packages/services/src/bots/workspaceHelpers.ts` (121 lines): which workspaces a bot may
//! use, and which one a user means.
//!
//! No type of its own.
//!
//! Proven by the `workspace-ref` (60), `allowed` (15) and `resolve` (72) rows of
//! lanes/t26/group_c_probe.out (node 26.15.0; 24.14.0, which the original pins, is not measured).

use zc_json::number::{is_js_whitespace, parse_int};
use zc_shared::bots::{ALL_BOT_WORKSPACES, BotConfig, BotWorkspaceRef};

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// The first of each text, in order (`[...new Set(texts)]`).
fn unique(texts: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut answer: Vec<String> = Vec::new();
    for text in texts {
        if !answer.contains(&text) {
            answer.push(text);
        }
    }
    answer
}

/// The key of a workspace: its identity, or its path when that is absent or blank.
pub fn get_workspace_key(workspace_path: &str, workspace_identity: Option<&str>) -> String {
    workspace_identity
        .map(js_trim)
        .filter(|identity| !identity.is_empty())
        .unwrap_or(workspace_path)
        .to_owned()
}

/// The last part of the path that is not empty, or the path itself.
pub fn get_workspace_label(workspace_path: &str) -> String {
    workspace_path
        .rsplit(['\\', '/'])
        .find(|part| !part.is_empty())
        .unwrap_or(workspace_path)
        .to_owned()
}

/// The reference to the workspace at a path.
pub fn create_workspace_ref(
    workspace_path: &str,
    workspace_identity: Option<&str>,
) -> BotWorkspaceRef {
    BotWorkspaceRef {
        id: get_workspace_key(workspace_path, workspace_identity),
        label: get_workspace_label(workspace_path),
        workspace_path: workspace_path.to_owned(),
        workspace_identity: workspace_identity.map(str::to_owned),
        project_id: None,
        host_id: None,
        root_paths: None,
    }
}

fn contains(texts: &[String], text: &str) -> bool {
    texts.iter().any(|it| it == text)
}

fn is_all_workspaces_allowed(allowed_workspaces: &[String]) -> bool {
    allowed_workspaces.is_empty() || contains(allowed_workspaces, ALL_BOT_WORKSPACES)
}

/// The allowed ids, trimmed, each once; the wildcard alone when all are allowed.
pub fn normalize_allowed_workspaces(allowed_workspaces: &[String]) -> Vec<String> {
    let workspace_ids: Vec<String> = allowed_workspaces
        .iter()
        .map(|item| js_trim(item))
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect();
    if is_all_workspaces_allowed(&workspace_ids) {
        return vec![ALL_BOT_WORKSPACES.to_owned()];
    }
    unique(workspace_ids)
}

/// Whether a workspace is allowed; an empty list allows every one.
pub fn is_workspace_allowed(workspace_id: &str, allowed_workspaces: &[String]) -> bool {
    is_all_workspaces_allowed(allowed_workspaces) || contains(allowed_workspaces, workspace_id)
}

/// The workspaces that are allowed, in their order.
pub fn filter_allowed_workspaces<'a>(
    workspaces: &'a [BotWorkspaceRef],
    allowed_workspaces: &[String],
) -> Vec<&'a BotWorkspaceRef> {
    workspaces
        .iter()
        .filter(|workspace| is_workspace_allowed(&workspace.id, allowed_workspaces))
        .collect()
}

/// The id of the one workspace that a configured value names; the value itself when none or more
/// than one does.
fn resolve_canonical_workspace_id(value: &str, workspaces: &[BotWorkspaceRef]) -> Option<String> {
    let trimmed = js_trim(value);
    if trimmed.is_empty() {
        return None;
    }
    if workspaces.iter().any(|workspace| workspace.id == trimmed) {
        return Some(trimmed.to_owned());
    }
    let mut candidates = workspaces.iter().filter(|workspace| {
        let identity = workspace.workspace_identity.as_deref();
        identity == Some(trimmed)
            || (identity.is_none_or(str::is_empty)
                && workspace
                    .root_paths
                    .as_ref()
                    .is_some_and(|roots| contains(roots, trimmed)))
            || workspace.workspace_path == trimmed
    });
    match (candidates.next(), candidates.next()) {
        (Some(only), None) => Some(only.id.clone()),
        _ => Some(trimmed.to_owned()),
    }
}

/// The allowed ids of a bot's settings, each by the id of the workspace that it names.
pub fn normalize_configured_allowed_workspaces(
    allowed_workspaces: &[String],
    workspaces: &[BotWorkspaceRef],
) -> Vec<String> {
    let normalized = normalize_allowed_workspaces(allowed_workspaces);
    if is_all_workspaces_allowed(&normalized) {
        return vec![ALL_BOT_WORKSPACES.to_owned()];
    }
    unique(normalized.into_iter().map(|workspace_id| {
        resolve_canonical_workspace_id(&workspace_id, workspaces).unwrap_or(workspace_id)
    }))
}

/// The first workspace that a bot may use.
pub fn first_allowed_workspace<'a>(
    workspace_refs: &'a [BotWorkspaceRef],
    bot: &BotConfig,
) -> Option<&'a BotWorkspaceRef> {
    filter_allowed_workspaces(workspace_refs, &bot.allowed_workspaces)
        .first()
        .copied()
}

fn normalize_text(value: &str) -> String {
    js_trim(value).to_lowercase()
}

/// The allowed workspace that a user names: by its number in the list, from 1, then by its id, then
/// by its label, path or key when exactly one has it. A text that begins with a number above 0 is a
/// number, whatever follows it.
pub fn resolve_workspace_by_value<'a>(
    workspace_refs: &'a [BotWorkspaceRef],
    value: &str,
    allowed_ids: &[String],
) -> Option<&'a BotWorkspaceRef> {
    let trimmed = js_trim(value);
    let index = parse_int(trimmed, 10);
    let workspaces = filter_allowed_workspaces(workspace_refs, allowed_ids);
    if index.is_finite() && index > 0.0 {
        // A number beyond usize becomes the largest one: no list is that long.
        return workspaces.get(index as usize - 1).copied();
    }
    if let Some(exact) = workspaces.iter().find(|workspace| workspace.id == trimmed) {
        return Some(exact);
    }
    let normalized = normalize_text(trimmed);
    let mut matches = workspaces.into_iter().filter(|workspace| {
        normalize_text(&workspace.label) == normalized
            || workspace.workspace_path == trimmed
            || get_workspace_key(
                &workspace.workspace_path,
                workspace.workspace_identity.as_deref(),
            ) == trimmed
    });
    match (matches.next(), matches.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_shared::bots::{
        BotAllowedCommands, BotCurrentOptions, BotProvider, normalize_bot_reply_granularity,
    };

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_c_probe.out");

    /// The rows of one kind; `count` is how many the record holds.
    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    fn texts(value: &Value) -> Vec<String> {
        serde_json::from_value(value.clone()).expect("a list of texts")
    }

    fn refs() -> Vec<BotWorkspaceRef> {
        serde_json::from_value(rows("refs", 1)[0]["refs"].clone()).expect("a list of workspaces")
    }

    fn bot(allowed_workspaces: Vec<String>) -> BotConfig {
        BotConfig {
            id: "b".to_owned(),
            name: "b".to_owned(),
            provider: BotProvider::Telegram,
            enabled: true,
            credential_ref: None,
            webhook_secret_ref: None,
            webhook_url: None,
            webhook_auth_header_name: None,
            feishu_app_id: None,
            provider_user_id: None,
            display_name: None,
            allowed_workspaces,
            allowed_commands: BotAllowedCommands {
                status: true,
                new: true,
                workspace: true,
                model: true,
                mode: None,
                thought_level: true,
                sandbox_mode: None,
                approval_policy: None,
                cli: None,
                reply: true,
            },
            current_options: BotCurrentOptions::default(),
            reply_mode: normalize_bot_reply_granularity(BotProvider::Telegram, None),
        }
    }

    #[test]
    fn a_reference_is_that_of_the_original() {
        for (index, row) in rows("workspace-ref", 60).iter().enumerate() {
            let path = row["path"].as_str().expect("a path");
            let identity = row["identity"].as_str();
            assert_eq!(
                get_workspace_key(path, identity),
                row["key"],
                "key, row {index}"
            );
            assert_eq!(
                get_workspace_label(path),
                row["label"],
                "label, row {index}"
            );
            assert_eq!(
                json!(create_workspace_ref(path, identity)),
                row["answer"],
                "reference, row {index}"
            );
        }
    }

    #[test]
    fn a_list_of_allowed_workspaces_is_read_as_by_the_original() {
        let refs = refs();
        for row in rows("allowed", 15) {
            let allowed = texts(&row["allowed"]);
            let name = &row["allowed"];
            assert_eq!(
                json!(normalize_allowed_workspaces(&allowed)),
                row["normalized"],
                "{name}: normalized"
            );
            assert_eq!(
                json!(normalize_configured_allowed_workspaces(&allowed, &refs)),
                row["configured"],
                "{name}: configured"
            );
            assert_eq!(
                json!(normalize_configured_allowed_workspaces(&allowed, &[])),
                row["configuredWithout"],
                "{name}: configured, no workspace known"
            );
            for case in row["is"].as_array().expect("a list") {
                let id = case[0].as_str().expect("an id");
                assert_eq!(
                    is_workspace_allowed(id, &allowed),
                    case[1] == true,
                    "{name}: is {id} allowed"
                );
            }
            let filtered: Vec<&str> = filter_allowed_workspaces(&refs, &allowed)
                .iter()
                .map(|workspace| workspace.id.as_str())
                .collect();
            assert_eq!(json!(filtered), row["filtered"], "{name}: filtered");
            let first = first_allowed_workspace(&refs, &bot(allowed));
            assert_eq!(
                json!(first.map(|workspace| &workspace.id)),
                row["first"],
                "{name}: first"
            );
        }
    }

    #[test]
    fn a_value_names_the_workspace_that_it_names_in_the_original() {
        let refs = refs();
        for row in rows("resolve", 72) {
            let value = row["value"].as_str().expect("a text");
            let answer = resolve_workspace_by_value(&refs, value, &texts(&row["allowed"]));
            assert_eq!(
                json!(answer.map(|workspace| &workspace.id)),
                row["answer"],
                "{value:?} of {}",
                row["allowed"]
            );
        }
    }
}
