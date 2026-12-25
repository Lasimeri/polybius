//! Port of `packages/services/src/hooks/workspaceHookSettingsModel.ts` (283 lines): turns the hooks
//! of the settings files into the list the settings page shows, and that list back into the
//! `events` of this program's file.
//!
//! RECORDED DEVIATION: a legacy hook with a member whose value [`Hook`] cannot hold is not listed; it
//! stands beside the list as a [`RefusedLegacyHook`] with its place and the member's name, never the
//! value. The original casts the unchecked file to its types and lists such a hook (21 rows
//! `legacy`, for one a `timeout` that is a text). It is no silent omission, because hooksStore.ts
//! (line 294) can import a legacy hook into this program's own file: a caller shows what was
//! refused. The other hooks keep the ids they have in the original.
//!
//! Where the original's own answer can be given, it is the port's answer too, its errors included:
//! a null matcher, a null hook and `hooks` that is no list end the call with the original's
//! TypeError (5 rows); a `command` that is empty, 0, false or null skips the hook; a `timeoutMs`
//! that is null, a truth value, a text or a list is made a number as JavaScript makes it one.
//!
//! Differences: the two legacy types are the JSON object itself, for nothing checks the file before
//! the cast. The events that are written are an ordered JSON object and not `WorkspaceHookEvents`,
//! because hooksService.ts (line 298) writes them into the user's file, where the order shows.
//!
//! No Debug: the three inputs and [`LegacyHooks`]; they hold the commands a user wrote.
//!
//! Proven by the rows `user` (56), `project` (10), `legacy` (92), `events` (25) and `root-enabled`
//! (75) of lanes/t26/group_i_probe.out (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::collections::HashSet;

use serde_json::{Map, Value};
use zc_json::number::canonical;
use zc_json::stringify::js_entries;
use zc_libs::posix_path::dirname;
use zc_shared::errors::SharedError;
use zc_shared::hooks::{
    Hook, HookConfiguredState, HookEvent, HookShell, HookType, WorkspaceHookDiscoveryState,
};
use zc_shared::settings_source::{
    SettingsDirectoryLocation, SettingsDirectoryScope, SettingsDirectorySource,
};
use zc_shared::workspace_hook_config::{
    WorkspaceHookCommandShell, WorkspaceHookDefinition, WorkspaceHookEventName,
    WorkspaceHookMatcherConfig, WorkspaceHookRuntimeRoot, WorkspaceHookSourceInput,
};
use zc_shared::workspace_hook_digest::{
    CanonicalWorkspaceHookEntryData, CanonicalWorkspaceHookType, ResolveWorkspaceHookEntriesInput,
    WorkspaceHookBundleSnapshotData, resolve_workspace_hook_entries,
};
use zc_shared::zcode_protocol::index::True;
use zc_shared::zcode_protocol_v4::workspace_hook_review::WorkspaceHookReviewTrustState;

use crate::fs::fs_fault_injection::js_string;

/// The members a hook's type knows; every other one is custom.
const KNOWN_MEMBERS: [&str; 9] = [
    "type",
    "command",
    "args",
    "async",
    "enabled",
    "shell",
    "statusMessage",
    "timeout",
    "timeoutMs",
];

/// `Math.round`.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

fn custom_hook_fields(extra: &Map<String, Value>) -> Option<Map<String, Value>> {
    let custom: Map<String, Value> = extra
        .iter()
        .filter(|(name, _)| !KNOWN_MEMBERS.contains(&name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    (!custom.is_empty()).then_some(custom)
}

fn hook_event(name: WorkspaceHookEventName) -> HookEvent {
    match name {
        WorkspaceHookEventName::SessionStart => HookEvent::SessionStart,
        WorkspaceHookEventName::UserPromptSubmit => HookEvent::UserPromptSubmit,
        WorkspaceHookEventName::PreToolUse => HookEvent::PreToolUse,
        WorkspaceHookEventName::PermissionRequest => HookEvent::PermissionRequest,
        WorkspaceHookEventName::PostToolUse => HookEvent::PostToolUse,
        WorkspaceHookEventName::PostToolUseFailure => HookEvent::PostToolUseFailure,
        WorkspaceHookEventName::Stop => HookEvent::Stop,
    }
}

fn matchers_of(
    source: &WorkspaceHookSourceInput,
    event: WorkspaceHookEventName,
) -> Option<&Vec<WorkspaceHookMatcherConfig>> {
    let events = source.hooks.events.as_ref()?;
    match event {
        WorkspaceHookEventName::SessionStart => events.session_start.as_ref(),
        WorkspaceHookEventName::UserPromptSubmit => events.user_prompt_submit.as_ref(),
        WorkspaceHookEventName::PreToolUse => events.pre_tool_use.as_ref(),
        WorkspaceHookEventName::PermissionRequest => events.permission_request.as_ref(),
        WorkspaceHookEventName::PostToolUse => events.post_tool_use.as_ref(),
        WorkspaceHookEventName::PostToolUseFailure => events.post_tool_use_failure.as_ref(),
        WorkspaceHookEventName::Stop => events.stop.as_ref(),
    }
}

/// The declaration an entry was made from.
fn raw_hook<'a>(
    source: &'a WorkspaceHookSourceInput,
    entry: &CanonicalWorkspaceHookEntryData,
) -> Result<&'a WorkspaceHookDefinition, SharedError> {
    let at = |index: u64| usize::try_from(index).ok();
    matchers_of(source, entry.event)
        .and_then(|matchers| matchers.get(at(entry.matcher_index)?))
        .and_then(|matcher| matcher.hooks.get(at(entry.hook_index)?))
        .ok_or_else(|| {
            SharedError::message(format!(
                "Workspace Hook provenance is incomplete for {}",
                entry.review_item_id
            ))
        })
}

/// What a hook of a project has beside its configured state.
struct ProjectHook<'a> {
    workspace_identity: &'a str,
    bundle_digest: &'a str,
    trust_state: WorkspaceHookReviewTrustState,
}

fn to_hook(
    entry: &CanonicalWorkspaceHookEntryData,
    source: &WorkspaceHookSourceInput,
    id: String,
    location: SettingsDirectoryLocation,
    project: Option<ProjectHook<'_>>,
) -> Result<Hook, SharedError> {
    let configured = HookConfiguredState {
        source_root_enabled: entry.source_root_enabled,
        declaration_enabled: entry.declaration_enabled,
        runtime_hooks_enabled: entry.runtime_hooks_enabled,
        configured_enabled: entry.configured_enabled,
        source_path: source.canonical_path.clone(),
    };
    let (timeout, timeout_ms, extra) = match raw_hook(source, entry)? {
        WorkspaceHookDefinition::Command(raw) => (raw.timeout, raw.timeout_ms, &raw.extra),
        WorkspaceHookDefinition::Process(raw) => (None, raw.timeout_ms, &raw.extra),
    };
    let is_command = entry.type_ == CanonicalWorkspaceHookType::Command;
    Ok(Hook {
        id,
        event: hook_event(entry.event),
        matcher: entry.matcher.clone(),
        type_: if is_command {
            HookType::Command
        } else {
            HookType::Process
        },
        command: entry.command.clone(),
        args: (!is_command).then(|| entry.args.clone().unwrap_or_default()),
        async_: entry.async_.filter(|_| is_command),
        shell: match &entry.shell {
            Some(WorkspaceHookCommandShell::Default(true)) if is_command => {
                Some(HookShell::Default(True))
            }
            Some(WorkspaceHookCommandShell::Path(path)) if is_command => {
                Some(HookShell::Command(path.clone()))
            }
            // The schema of the file refuses `false`.
            _ => None,
        },
        status_message: entry.status_message.clone().filter(|it| !it.is_empty()),
        timeout: timeout.or_else(|| timeout_ms.map(|it| js_round(it) / 1000.0)),
        enabled: entry.configured_enabled,
        editable: Some(entry.editable),
        workspace_hook: project.map(|project| WorkspaceHookDiscoveryState {
            configured: configured.clone(),
            review_item_id: entry.review_item_id.clone(),
            workspace_identity: project.workspace_identity.to_owned(),
            bundle_digest: project.bundle_digest.to_owned(),
            hook_declaration_digest: entry.hook_declaration_digest.clone(),
            source_file_index: entry.source_file_index,
            trust_state: Some(project.trust_state),
        }),
        configured_state: Some(configured),
        custom: custom_hook_fields(extra),
        location: Some(location),
    })
}

/// What [`from_project_snapshot`] reads.
pub struct ProjectSnapshotInput<'a> {
    /// The sources, in the order the snapshot counts them.
    pub sources: &'a [WorkspaceHookSourceInput],
    /// The snapshot; without one there are no hooks.
    pub snapshot: Option<&'a WorkspaceHookBundleSnapshotData>,
    /// The identity of the workspace.
    pub workspace_identity: &'a str,
    /// Its path.
    pub workspace_path: &'a str,
    /// The digests of the declarations the user has trusted for good.
    pub persistent_trusted_digests: Option<&'a HashSet<String>>,
}

/// The hooks of a project, with what a review of them needs.
pub fn from_project_snapshot(input: &ProjectSnapshotInput<'_>) -> Result<Vec<Hook>, SharedError> {
    let Some(snapshot) = input.snapshot else {
        return Ok(Vec::new());
    };
    snapshot
        .hooks
        .iter()
        .map(|entry| {
            let source = usize::try_from(entry.source_file_index)
                .ok()
                .and_then(|index| input.sources.get(index))
                .ok_or_else(|| {
                    SharedError::message(format!(
                        "Workspace Hook source is missing for {}",
                        entry.review_item_id
                    ))
                })?;
            let location = SettingsDirectoryLocation {
                source: SettingsDirectorySource::Zcode,
                scope: SettingsDirectoryScope::Project,
                directory_path: dirname(&source.canonical_path),
                project_path: Some(input.workspace_path.to_owned()),
            };
            let trusted = input
                .persistent_trusted_digests
                .is_some_and(|digests| digests.contains(&entry.hook_declaration_digest));
            let project = ProjectHook {
                workspace_identity: input.workspace_identity,
                bundle_digest: &snapshot.bundle_digest,
                trust_state: if trusted {
                    WorkspaceHookReviewTrustState::TrustedPersistent
                } else {
                    WorkspaceHookReviewTrustState::PendingTrust
                },
            };
            let id = entry.review_item_id.clone();
            to_hook(entry, source, id, location, Some(project))
        })
        .collect()
}

/// What [`from_user_zcode_source`] reads.
pub struct UserZCodeSourceInput<'a> {
    /// The user's own file; without one there are no hooks.
    pub source: Option<&'a WorkspaceHookSourceInput>,
    /// The merged hooks root.
    pub runtime_root: WorkspaceHookRuntimeRoot,
    /// The path of the workspace.
    pub workspace_path: &'a str,
    /// Where the file lies.
    pub location: &'a SettingsDirectoryLocation,
}

/// The hooks of the user's own file.
pub fn from_user_zcode_source(input: &UserZCodeSourceInput<'_>) -> Result<Vec<Hook>, SharedError> {
    let Some(source) = input.source else {
        return Ok(Vec::new());
    };
    resolve_workspace_hook_entries(ResolveWorkspaceHookEntriesInput {
        workspace_path: input.workspace_path,
        sources: std::slice::from_ref(source),
        runtime_root: input.runtime_root,
    })
    .iter()
    .enumerate()
    .map(|(index, entry)| {
        let id = format!("hook-zcode-user-{index}");
        to_hook(entry, source, id, input.location.clone(), None)
    })
    .collect()
}

/// What [`from_legacy_hooks_config`] reads.
pub struct LegacyHooksInput<'a> {
    /// The settings file of another agent, as it was read.
    pub legacy_config: Option<&'a Map<String, Value>>,
    /// Where the file lies.
    pub location: &'a SettingsDirectoryLocation,
    /// The event a name stands for, if it stands for one.
    pub is_hook_event: fn(&str) -> Option<HookEvent>,
}

/// Reading a member of null, worded as node words it.
fn null_error(member: &str) -> SharedError {
    SharedError::Error {
        name: "TypeError".to_owned(),
        message: format!("Cannot read properties of null (reading '{member}')"),
    }
}

/// Whether JavaScript takes a JSON value for true.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64() != Some(0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The timeout of a legacy hook in seconds, or the name of the member that cannot be one.
fn legacy_timeout(hook: &Map<String, Value>) -> Result<Option<f64>, &'static str> {
    match hook.get("timeout") {
        None | Some(Value::Null) => {}
        Some(value) => return value.as_f64().map(Some).ok_or("timeout"),
    }
    let milliseconds = match hook.get("timeoutMs") {
        None => return Ok(None),
        Some(Value::Null) => Some(0.0),
        Some(Value::Bool(value)) => Some(f64::from(u8::from(*value))),
        Some(Value::Number(value)) => value.as_f64(),
        Some(Value::String(value)) => Some(zc_json::number::parse_js_number(value)),
        Some(value @ Value::Array(_)) => Some(zc_json::number::parse_js_number(&js_string(value))),
        Some(Value::Object(_)) => None,
    };
    let seconds = milliseconds.map(|it| js_round(it / 1000.0));
    seconds
        .filter(|it| it.is_finite())
        .map(Some)
        .ok_or("timeoutMs")
}

/// A hook of another agent without its id, its event and its location; `None` for an entry the
/// original passes over; the name of the member whose value no [`Hook`] can hold.
fn legacy_hook(
    hook: &Map<String, Value>,
    matcher: Option<&Value>,
) -> Result<Option<Hook>, &'static str> {
    let type_ = match hook.get("type").and_then(Value::as_str) {
        Some("command") => HookType::Command,
        Some("process") => HookType::Process,
        _ => return Ok(None),
    };
    let command = match hook.get("command") {
        Some(value) if is_truthy(value) => value.as_str().ok_or("command")?,
        _ => return Ok(None),
    };
    let args = match hook.get("args") {
        _ if type_ == HookType::Command => None,
        None | Some(Value::Null) => Some(Vec::new()),
        Some(value) => {
            let texts = value.as_array().and_then(|values| {
                let texts = values.iter().map(|it| it.as_str().map(str::to_owned));
                texts.collect::<Option<Vec<String>>>()
            });
            Some(texts.ok_or("args")?)
        }
    };
    let shell = match hook.get("shell") {
        None => None,
        Some(Value::Bool(true)) => Some(HookShell::Default(True)),
        Some(Value::String(path)) => Some(HookShell::Command(path.clone())),
        Some(_) => return Err("shell"),
    };
    let status_message = match hook.get("statusMessage") {
        Some(value) if is_truthy(value) => Some(value.as_str().ok_or("statusMessage")?.to_owned()),
        _ => None,
    };
    Ok(Some(Hook {
        id: String::new(),
        event: HookEvent::Stop,
        matcher: match matcher {
            None => None,
            Some(value) => Some(value.as_str().ok_or("matcher")?.to_owned()),
        },
        type_,
        command: command.to_owned(),
        args,
        async_: match hook.get("async") {
            None => None,
            Some(value) => Some(value.as_bool().ok_or("async")?),
        },
        shell,
        status_message,
        timeout: legacy_timeout(hook)?,
        enabled: false,
        editable: Some(false),
        configured_state: None,
        workspace_hook: None,
        custom: None,
        location: None,
    }))
}

/// The wire form of a unit variant.
fn wire_name(value: impl serde::Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        _ => String::new(),
    }
}

/// The hooks of another agent's settings file and, beside them, what could not be listed.
pub struct LegacyHooks {
    /// Neither enabled nor editable.
    pub hooks: Vec<Hook>,
    /// In the order of the file.
    pub refused: Vec<RefusedLegacyHook>,
}

/// A legacy hook with a value that no [`Hook`] can hold: its place, never the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefusedLegacyHook {
    pub event: HookEvent,
    pub matcher_index: usize,
    pub hook_index: usize,
    /// The first member that cannot be held.
    pub member: &'static str,
}

/// Walking through a value that is no list, worded as node words it.
fn not_iterable_error(value: &Value) -> SharedError {
    let what = match value {
        Value::Bool(_) => format!("boolean {}", js_string(value)),
        Value::Number(_) => format!("number {}", js_string(value)),
        _ => "object".to_owned(),
    };
    SharedError::Error {
        name: "TypeError".to_owned(),
        message: format!("{what} is not iterable (cannot read property Symbol(Symbol.iterator))"),
    }
}

/// Lists the hooks of another agent's settings file.
pub fn from_legacy_hooks_config(input: &LegacyHooksInput<'_>) -> Result<LegacyHooks, SharedError> {
    let (mut hooks, mut refused) = (Vec::new(), Vec::new());
    let events = input
        .legacy_config
        .and_then(|config| config.get("hooks"))
        .and_then(Value::as_object);
    let source = wire_name(input.location.source);
    let scope = wire_name(input.location.scope);
    for (name, matchers) in events.map(js_entries).unwrap_or_default() {
        let (Some(event), Some(matchers)) = ((input.is_hook_event)(name), matchers.as_array())
        else {
            continue;
        };
        for (matcher_index, matcher) in matchers.iter().enumerate() {
            if matcher.is_null() {
                return Err(null_error("hooks"));
            }
            let entries = match matcher.get("hooks") {
                // The letters of a text are entries without a type.
                None | Some(Value::Null | Value::String(_)) => continue,
                Some(Value::Array(entries)) => entries,
                Some(other) => return Err(not_iterable_error(other)),
            };
            for (hook_index, entry) in entries.iter().enumerate() {
                if entry.is_null() {
                    return Err(null_error("type"));
                }
                let Some(entry) = entry.as_object() else {
                    continue;
                };
                // The original lists a refused hook too: the ids behind it stay as they are there.
                let number = hooks.len() + refused.len();
                match legacy_hook(entry, matcher.get("matcher")) {
                    Ok(None) => {}
                    Ok(Some(hook)) => hooks.push(Hook {
                        id: format!("hook-{source}-{scope}-{number}"),
                        event,
                        location: Some(input.location.clone()),
                        ..hook
                    }),
                    Err(member) => refused.push(RefusedLegacyHook {
                        event,
                        matcher_index,
                        hook_index,
                        member,
                    }),
                }
            }
        }
    }
    Ok(LegacyHooks { hooks, refused })
}

/// The `enabled` to write: what the declaration said, unless the user has switched the hook.
fn writable_enabled(hook: &Hook) -> bool {
    match &hook.configured_state {
        Some(state) if hook.enabled == state.configured_enabled => state.declaration_enabled,
        _ => hook.enabled,
    }
}

fn number(value: f64) -> Value {
    canonical(value).map_or(Value::Null, Value::Number)
}

/// A hook as its declaration. The custom members come first, and a known one takes the place of a
/// custom one of its name.
fn writable_hook(hook: &Hook) -> Value {
    let mut written = hook.custom.clone().unwrap_or_default();
    let mut put = |name: &str, value: Value| {
        written.insert(name.to_owned(), value);
    };
    put("type", Value::String(wire_name(hook.type_)));
    put("command", Value::String(hook.command.clone()));
    put("enabled", Value::Bool(writable_enabled(hook)));
    if let Some(text) = hook.status_message.as_ref().filter(|it| !it.is_empty()) {
        put("statusMessage", Value::String(text.clone()));
    }
    let timeout = hook.timeout.filter(|it| *it != 0.0 && !it.is_nan());
    match hook.type_ {
        HookType::Command => {
            if hook.async_ == Some(true) {
                put("async", Value::Bool(true));
            }
            match &hook.shell {
                Some(HookShell::Default(True)) => put("shell", Value::Bool(true)),
                Some(HookShell::Command(path)) if !path.is_empty() => {
                    put("shell", Value::String(path.clone()));
                }
                _ => {}
            }
            if let Some(seconds) = timeout {
                put("timeout", number(seconds));
            }
        }
        HookType::Process => {
            if let Some(args) = hook.args.as_ref().filter(|it| !it.is_empty()) {
                let args = args.iter().cloned().map(Value::String).collect();
                put("args", Value::Array(args));
            }
            if let Some(seconds) = timeout {
                put("timeoutMs", number(seconds * 1000.0));
            }
        }
    }
    Value::Object(written)
}

/// The `events` of this program's file for `hooks`, in the order of the hooks.
pub fn to_zcode_hooks_events(hooks: &[Hook]) -> Map<String, Value> {
    // A matcher with an empty text is written without one, so no later hook with an empty text
    // finds it, but one without a matcher does.
    type Matcher<'a> = (Option<&'a str>, Vec<Value>);
    let mut events: Vec<(HookEvent, Vec<Matcher<'_>>)> = Vec::new();
    for hook in hooks {
        let at = events
            .iter()
            .position(|(event, _)| *event == hook.event)
            .unwrap_or_else(|| {
                events.push((hook.event, Vec::new()));
                events.len() - 1
            });
        let matchers = &mut events[at].1;
        let wanted = hook.matcher.as_deref();
        let at = matchers
            .iter()
            .position(|(matcher, _)| *matcher == wanted)
            .unwrap_or_else(|| {
                matchers.push((wanted.filter(|it| !it.is_empty()), Vec::new()));
                matchers.len() - 1
            });
        matchers[at].1.push(writable_hook(hook));
    }
    events
        .into_iter()
        .map(|(event, matchers)| {
            let matchers = matchers.into_iter().map(|(matcher, hooks)| {
                let mut written = Map::new();
                if let Some(matcher) = matcher {
                    written.insert("matcher".to_owned(), Value::String(matcher.to_owned()));
                }
                written.insert("hooks".to_owned(), Value::Array(hooks));
                Value::Object(written)
            });
            (wire_name(event), Value::Array(matchers.collect()))
        })
        .collect()
}

/// Whether the root of the file must be enabled: a hook that was just switched on needs it.
pub fn resolve_next_root_enabled(existing: Option<bool>, hooks: &[Hook]) -> Option<bool> {
    let switched_on = hooks.iter().any(|hook| {
        hook.enabled
            && hook
                .configured_state
                .as_ref()
                .is_none_or(|state| hook.enabled != state.configured_enabled)
    });
    if switched_on { Some(true) } else { existing }
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde_json::json;
    use zc_json::stringify::to_string;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_i_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    /// A member of a row as its type; the failure names no value.
    fn read<T: DeserializeOwned>(value: &Value, what: &str) -> T {
        match serde_json::from_value(value.clone()) {
            Ok(value) => value,
            Err(_) => panic!("{what} does not fit its type"),
        }
    }

    fn error(error: &SharedError) -> Value {
        let SharedError::Error { name, message } = error else {
            panic!("another kind of error");
        };
        json!({ "name": name, "message": message })
    }

    /// Compares without printing the hooks.
    fn same(answer: &Result<Vec<Hook>, SharedError>, row: &Value, case: &str) {
        match answer {
            Ok(hooks) => {
                let hooks = serde_json::to_value(hooks).expect("hooks are JSON");
                assert!(hooks == row["answer"], "{case}: other hooks");
            }
            Err(it) => assert!(error(it) == row["error"], "{case}: {it}"),
        }
    }

    #[test]
    fn the_users_hooks_are_listed_as_in_the_original() {
        for (at, row) in rows("user", 56).iter().enumerate() {
            let input = &row["input"];
            let source: Option<WorkspaceHookSourceInput> = read(&input["source"], "the source");
            let location: SettingsDirectoryLocation = read(&input["location"], "the location");
            let answer = from_user_zcode_source(&UserZCodeSourceInput {
                source: source.as_ref(),
                runtime_root: read(&input["runtimeRoot"], "the root"),
                workspace_path: input["workspacePath"].as_str().expect("a path"),
                location: &location,
            });
            same(&answer, row, &format!("row {at}"));
        }
    }

    #[test]
    fn a_projects_hooks_are_listed_as_in_the_original() {
        for (at, row) in rows("project", 10).iter().enumerate() {
            let input = &row["input"];
            let sources: Vec<WorkspaceHookSourceInput> = read(&input["sources"], "the sources");
            let snapshot: Option<WorkspaceHookBundleSnapshotData> =
                read(&input["snapshot"], "the snapshot");
            let trusted: Option<HashSet<String>> = read(&row["trusted"], "the digests");
            let answer = from_project_snapshot(&ProjectSnapshotInput {
                sources: &sources,
                snapshot: snapshot.as_ref(),
                workspace_identity: input["workspaceIdentity"].as_str().expect("an identity"),
                workspace_path: input["workspacePath"].as_str().expect("a path"),
                persistent_trusted_digests: trusted.as_ref(),
            });
            same(&answer, row, &format!("row {at}"));
        }
    }

    fn known_event(name: &str) -> Option<HookEvent> {
        serde_json::from_value(json!(name)).ok()
    }

    type Refusal = (HookEvent, usize, usize, String);

    fn legacy(
        config: &Value,
        location: &SettingsDirectoryLocation,
    ) -> Result<(Vec<Hook>, Vec<Refusal>), SharedError> {
        let answer = from_legacy_hooks_config(&LegacyHooksInput {
            legacy_config: config.as_object(),
            location,
            is_hook_event: known_event,
        })?;
        let refusals = answer.refused.iter().map(|it| {
            let member = it.member.to_owned();
            (it.event, it.matcher_index, it.hook_index, member)
        });
        let refused = refusals.collect();
        Ok((answer.hooks, refused))
    }

    #[test]
    fn legacy_hooks_are_listed_or_refused_and_never_dropped() {
        let (mut listed, mut thrown, mut members) = (0, 0, Vec::new());
        for (at, row) in rows("legacy", 92).iter().enumerate() {
            let location: SettingsDirectoryLocation = read(&row["location"], "the location");
            let (hooks, refused) = match legacy(&row["legacyConfig"], &location) {
                Ok(answer) => answer,
                Err(it) => {
                    thrown += 1;
                    assert!(error(&it) == row["error"], "row {at}: another error");
                    continue;
                }
            };
            let original = row["answer"].as_array().expect("the original answers");
            // What the type can hold of the original's list, as it stands there.
            let holds = |hook: &&Value| {
                let read = serde_json::from_value::<Hook>((*hook).clone()).ok();
                read.and_then(|it| serde_json::to_value(it).ok()).as_ref() == Some(*hook)
            };
            let held: Vec<&Value> = original.iter().filter(holds).collect();
            let hooks = serde_json::to_value(hooks).expect("hooks are JSON");
            assert!(hooks == json!(held), "row {at}: other hooks");
            assert_eq!(held.len() + refused.len(), original.len(), "row {at}");
            listed += usize::from(refused.is_empty());
            members.extend(refused.into_iter().map(|(_, _, _, member)| member));
        }
        assert_eq!((listed, thrown), (66, 5));
        let expected = [
            "matcher",
            "matcher",
            "command",
            "timeoutMs",
            "timeout",
            "async",
            "async",
            "shell",
            "shell",
            "statusMessage",
            "command",
            "command",
            "timeout",
            "timeoutMs",
            "async",
            "shell",
            "statusMessage",
            "args",
            "args",
            "args",
            "args",
        ];
        assert_eq!(members, expected);
    }

    #[test]
    fn a_refusal_stands_beside_the_hooks_around_it() {
        let config = json!({ "hooks": { "Stop": [
            { "hooks": [] },
            { "hooks": [
                { "type": "command", "command": "a" },
                { "type": "command", "command": "b", "timeout": "a-private-text" },
                { "type": "command", "command": "c" },
            ] },
        ] } });
        let row = &rows("legacy", 92)[0];
        let location: SettingsDirectoryLocation = read(&row["location"], "the location");
        let Ok((hooks, refused)) = legacy(&config, &location) else {
            panic!("one refused hook ends the list");
        };
        let listed: Vec<(&str, bool)> = hooks
            .iter()
            .map(|hook| {
                let number = hook.id.rsplit('-').next().expect("a number");
                (number, ["a", "c"].contains(&hook.command.as_str()))
            })
            .collect();
        assert_eq!(listed, [("0", true), ("2", true)]);
        assert_eq!(refused, [(HookEvent::Stop, 1, 1, "timeout".to_owned())]);
    }

    #[test]
    fn events_are_written_as_in_the_original() {
        for (at, row) in rows("events", 25).iter().enumerate() {
            let hooks: Vec<Hook> = read(&row["hooks"], "the hooks");
            let events = to_string(&Value::Object(to_zcode_hooks_events(&hooks)));
            assert!(row["answer"] == events, "row {at}: other events");
        }
        for (at, row) in rows("root-enabled", 75).iter().enumerate() {
            let hooks: Vec<Hook> = read(&row["hooks"], "the hooks");
            let answer = resolve_next_root_enabled(row["existing"].as_bool(), &hooks);
            assert_eq!(answer, row["answer"].as_bool(), "root row {at}");
        }
    }
}
