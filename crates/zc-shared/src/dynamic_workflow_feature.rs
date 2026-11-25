//! Port of `packages/shared/src/dynamic-workflow-feature.ts`: the gray release of Dynamic
//! Workflow, the value domain of the server feature key and the client snapshot.
//!
//! The server `/api/v1/client/configs` sends `data.configs.dynamicWorkflow.mode`.
//!
//! Only the value domain, the normalisation and the snapshot shape shared by the three sides
//! (host services, desktop main, UI) live here; fetching the remote value, overriding and
//! distributing it belong to their owners, and the shared layer sends no request.
//!
//! `unknown` inputs are `Option<&Value>` (`None` is `undefined`). The environment of
//! [`DynamicWorkflowResolveInput`] is a slice of name and value pairs.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::is_js_whitespace;

/// Every mode, in declaration order.
pub const DYNAMIC_WORKFLOW_MODES: [DynamicWorkflowMode; 3] = [
    DynamicWorkflowMode::Disabled,
    DynamicWorkflowMode::OnDemand,
    DynamicWorkflowMode::AlwaysOn,
];

/// One of [`DYNAMIC_WORKFLOW_MODES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DynamicWorkflowMode {
    /// `"disabled"`
    Disabled,
    /// `"onDemand"`
    OnDemand,
    /// `"alwaysOn"`
    AlwaysOn,
}

impl DynamicWorkflowMode {
    /// The mode as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            DynamicWorkflowMode::Disabled => "disabled",
            DynamicWorkflowMode::OnDemand => "onDemand",
            DynamicWorkflowMode::AlwaysOn => "alwaysOn",
        }
    }
}

/// The environment variable of the local override. Its meaning has three tiers by build kind,
/// and desktop main **rewrites or deletes** it before forking the host (`buildHostProcessEnv` in
/// desktopRuntimeEnv.ts); the host only consumes it and no longer tells the sources apart:
/// - unpackaged dev: passes a valid value from the developer shell through;
/// - packaged preview: always writes `alwaysOn` and ignores the shell;
/// - packaged production: deletes the inherited value and never writes one.
///
/// A web or server host without main reads the process environment directly (set by operators
/// or developers).
pub const ZCODE_DYNAMIC_WORKFLOW_MODE_ENV: &str = "ZCODE_DYNAMIC_WORKFLOW_MODE";

/// The mode when the server sends no value, an invalid one or the request fails: fail closed,
/// as the off-peak task gray release does.
pub const DEFAULT_DYNAMIC_WORKFLOW_MODE: DynamicWorkflowMode = DynamicWorkflowMode::Disabled;

/// The mode named by a string value (surrounding whitespace allowed), or `None`.
pub fn normalize_dynamic_workflow_mode(value: Option<&Value>) -> Option<DynamicWorkflowMode> {
    let trimmed = value?.as_str()?.trim_matches(is_js_whitespace);
    DYNAMIC_WORKFLOW_MODES
        .into_iter()
        .find(|mode| mode.as_str() == trimmed)
}

/// The fold of "is the feature offered": `onDemand` and `alwaysOn` both mean on; the
/// `/workflow` entry of the catalogue, skills, the workflow tab of the automation page and the
/// Resume entry exist in both modes. They differ only in when the model tools are registered
/// (launch.md "On demand: activation"), which the CLI decides from the mode itself.
pub fn is_dynamic_workflow_mode_enabled(mode: DynamicWorkflowMode) -> bool {
    mode != DynamicWorkflowMode::Disabled
}

/// The source of the snapshot, for observation: the UI and the logs tell "server off" from
/// "local override" by it. It only describes where the offer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DynamicWorkflowClientConfigSource {
    /// `"remote"`
    Remote,
    /// `"override"`
    Override,
    /// `"default"`
    Default,
}

/// The gray release snapshot (launch.md "Gray release", "The user's choice"), in two layers:
/// - offer: the server key or the local override decides the default mode, kept in
///   `offered_mode` (`disabled` is only a default as well);
/// - effective: an explicit choice of the user in settings always replaces the offered mode,
///   kept in `mode` and `enabled`.
///
/// Older consumers read `mode` and `enabled` and get the effective value; the settings page reads
/// `offered_mode` to place the "default" label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowClientConfig {
    /// The effective mode: the user's choice when there is one, otherwise `offered_mode`.
    pub mode: DynamicWorkflowMode,
    /// Equals `is_dynamic_workflow_mode_enabled(mode)`; a field of its own so no consumer writes
    /// the fold again.
    pub enabled: bool,
    /// Where the offer came from.
    pub source: DynamicWorkflowClientConfigSource,
    /// The mode the server (or the local override) offers: the effective mode when the user did
    /// not choose, and the "default" option of the settings page.
    pub offered_mode: DynamicWorkflowMode,
    /// The user's choice in effect; absent means following the offered mode (no choice or an
    /// invalid value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_mode: Option<DynamicWorkflowMode>,
}

/// The snapshot of an offer without a user choice.
pub fn create_dynamic_workflow_client_config(
    offered_mode: DynamicWorkflowMode,
    source: DynamicWorkflowClientConfigSource,
) -> DynamicWorkflowClientConfig {
    DynamicWorkflowClientConfig {
        mode: offered_mode,
        enabled: is_dynamic_workflow_mode_enabled(offered_mode),
        source,
        offered_mode,
        user_mode: None,
    }
}

/// Reads the default mode the server offers in a snapshot (independent of the user's choice);
/// the settings row and the "workflow settings" of the hub appear only when it can be read.
/// `disabled` is a valid default too: the row still appears, with the "default" label on "off".
///
/// A snapshot may come from an older host without `offeredMode` (a new UI, such as the phone
/// remote bundle, connected to an old desktop). An old host ignores the user's choice, and
/// showing the row would only write the choice into a setting without effect, so an absent or
/// unreadable `offeredMode` returns `None`: only hosts that honour the choice write the field.
/// That case is a raw JSON snapshot, so this function takes the snapshot as JSON.
pub fn read_dynamic_workflow_offered_mode(config: &Value) -> Option<DynamicWorkflowMode> {
    normalize_dynamic_workflow_mode(config.get("offeredMode"))
}

/// The only implementation of "the server gives the default, the user's choice always wins"
/// (launch.md "The user's choice"):
/// - a valid user choice replaces the offered mode, even when the offer is `disabled`: the
///   feature is fully released, the server only decides the default;
/// - an absent or invalid value (old files, new values written by future versions) follows the
///   offered mode.
///
/// Derived from `offered_mode` only, so applying to a snapshot that already carries a choice
/// replaces it instead of stacking: the host latches the offer and reapplies the latest choice
/// on every use.
pub fn apply_dynamic_workflow_user_mode(
    config: &DynamicWorkflowClientConfig,
    user_mode: Option<&Value>,
) -> DynamicWorkflowClientConfig {
    let offer = create_dynamic_workflow_client_config(config.offered_mode, config.source);
    let Some(choice) = normalize_dynamic_workflow_mode(user_mode) else {
        return offer;
    };
    DynamicWorkflowClientConfig {
        mode: choice,
        enabled: is_dynamic_workflow_mode_enabled(choice),
        user_mode: Some(choice),
        ..offer
    }
}

/// The input of [`resolve_dynamic_workflow_client_config`].
#[derive(Debug, Clone, Copy, Default)]
pub struct DynamicWorkflowResolveInput<'a> {
    /// `configs.dynamicWorkflow` of the remote envelope (`None` is `undefined`).
    pub remote: Option<&'a Value>,
    /// The process environment as name and value pairs.
    pub env: Option<&'a [(&'a str, Option<&'a str>)]>,
    /// The stored user choice (`None` is `undefined`).
    pub user_mode: Option<&'a Value>,
}

/// Pure function: folds `configs.dynamicWorkflow` of the remote envelope and the local override
/// variable into the offer, then applies the user's choice. Offer priority: override, then a
/// valid remote value, then the default. A successful remote answer **without** the key also
/// counts as disabled: the server removing the key means off, and an old snapshot must not be
/// kept (the same rule as desktopContextPromptRollout).
pub fn resolve_dynamic_workflow_client_config(
    input: DynamicWorkflowResolveInput<'_>,
) -> DynamicWorkflowClientConfig {
    apply_dynamic_workflow_user_mode(&resolve_dynamic_workflow_offer(&input), input.user_mode)
}

fn resolve_dynamic_workflow_offer(
    input: &DynamicWorkflowResolveInput<'_>,
) -> DynamicWorkflowClientConfig {
    let override_value = input.env.and_then(|env| {
        env.iter()
            .find(|(name, _)| *name == ZCODE_DYNAMIC_WORKFLOW_MODE_ENV)
            .and_then(|(_, value)| value.map(|value| Value::String(value.to_owned())))
    });
    if let Some(mode) = normalize_dynamic_workflow_mode(override_value.as_ref()) {
        return create_dynamic_workflow_client_config(
            mode,
            DynamicWorkflowClientConfigSource::Override,
        );
    }
    let remote_mode = input
        .remote
        .filter(|remote| remote.is_object() || remote.is_array())
        .and_then(|remote| normalize_dynamic_workflow_mode(remote.get("mode")));
    if let Some(mode) = remote_mode {
        return create_dynamic_workflow_client_config(
            mode,
            DynamicWorkflowClientConfigSource::Remote,
        );
    }
    create_dynamic_workflow_client_config(
        DEFAULT_DYNAMIC_WORKFLOW_MODE,
        DynamicWorkflowClientConfigSource::Default,
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use DynamicWorkflowClientConfigSource as Source;
    use DynamicWorkflowMode as Mode;

    fn snapshot(mode: Mode, source: Source, offered: Mode, user: Option<Mode>) -> String {
        serde_json::to_string(&DynamicWorkflowClientConfig {
            mode,
            enabled: mode != Mode::Disabled,
            source,
            offered_mode: offered,
            user_mode: user,
        })
        .expect("serializes")
    }

    fn json_of(config: DynamicWorkflowClientConfig) -> String {
        serde_json::to_string(&config).expect("serializes")
    }

    fn remote_input(remote: &Value) -> DynamicWorkflowResolveInput<'_> {
        DynamicWorkflowResolveInput {
            remote: Some(remote),
            ..DynamicWorkflowResolveInput::default()
        }
    }

    // From test/dynamicWorkflowFeature.test.ts (DWG-01).
    #[test]
    fn valid_remote_values_take_effect() {
        for mode in DYNAMIC_WORKFLOW_MODES {
            let remote = json!({"mode": mode.as_str()});
            assert_eq!(
                json_of(resolve_dynamic_workflow_client_config(remote_input(
                    &remote
                ))),
                snapshot(mode, Source::Remote, mode, None)
            );
        }
        assert!(
            resolve_dynamic_workflow_client_config(remote_input(&json!({"mode": "onDemand"})))
                .enabled
        );
    }

    #[test]
    fn invalid_remote_values_fail_closed_to_the_default() {
        let default = snapshot(
            DEFAULT_DYNAMIC_WORKFLOW_MODE,
            Source::Default,
            DEFAULT_DYNAMIC_WORKFLOW_MODE,
            None,
        );
        assert_eq!(
            json_of(resolve_dynamic_workflow_client_config(
                DynamicWorkflowResolveInput::default()
            )),
            default
        );
        let cases = [
            json!(null),
            json!({"mode": "bogus"}),
            json!({"mode": 1}),
            json!({}),
            json!("alwaysOn"),
        ];
        for remote in cases {
            assert_eq!(
                json_of(resolve_dynamic_workflow_client_config(remote_input(
                    &remote
                ))),
                default,
                "{remote}"
            );
        }
    }

    #[test]
    fn the_local_override_wins_over_remote() {
        let remote = json!({"mode": "disabled"});
        let env = [(ZCODE_DYNAMIC_WORKFLOW_MODE_ENV, Some("alwaysOn"))];
        assert_eq!(
            json_of(resolve_dynamic_workflow_client_config(
                DynamicWorkflowResolveInput {
                    remote: Some(&remote),
                    env: Some(&env),
                    user_mode: None,
                }
            )),
            snapshot(Mode::AlwaysOn, Source::Override, Mode::AlwaysOn, None)
        );
        let remote = json!({"mode": "alwaysOn"});
        let env = [(ZCODE_DYNAMIC_WORKFLOW_MODE_ENV, Some("disabled"))];
        assert_eq!(
            json_of(resolve_dynamic_workflow_client_config(
                DynamicWorkflowResolveInput {
                    remote: Some(&remote),
                    env: Some(&env),
                    user_mode: None,
                }
            )),
            snapshot(Mode::Disabled, Source::Override, Mode::Disabled, None)
        );
    }

    #[test]
    fn invalid_or_empty_overrides_are_ignored_and_whitespace_is_trimmed() {
        let remote = json!({"mode": "alwaysOn"});
        let env = [(ZCODE_DYNAMIC_WORKFLOW_MODE_ENV, Some("yes"))];
        assert_eq!(
            json_of(resolve_dynamic_workflow_client_config(
                DynamicWorkflowResolveInput {
                    remote: Some(&remote),
                    env: Some(&env),
                    user_mode: None,
                }
            )),
            snapshot(Mode::AlwaysOn, Source::Remote, Mode::AlwaysOn, None)
        );
        let env = [(ZCODE_DYNAMIC_WORKFLOW_MODE_ENV, Some(""))];
        assert_eq!(
            resolve_dynamic_workflow_client_config(DynamicWorkflowResolveInput {
                env: Some(&env),
                ..DynamicWorkflowResolveInput::default()
            })
            .source,
            Source::Default
        );
        let env = [(ZCODE_DYNAMIC_WORKFLOW_MODE_ENV, Some(" alwaysOn "))];
        assert_eq!(
            json_of(resolve_dynamic_workflow_client_config(
                DynamicWorkflowResolveInput {
                    env: Some(&env),
                    ..DynamicWorkflowResolveInput::default()
                }
            )),
            snapshot(Mode::AlwaysOn, Source::Override, Mode::AlwaysOn, None)
        );
    }

    #[test]
    fn normalizes_only_the_three_values() {
        assert_eq!(
            normalize_dynamic_workflow_mode(Some(&json!("disabled"))),
            Some(Mode::Disabled)
        );
        assert_eq!(
            normalize_dynamic_workflow_mode(Some(&json!("onDemand"))),
            Some(Mode::OnDemand)
        );
        assert_eq!(
            normalize_dynamic_workflow_mode(Some(&json!("alwaysOn"))),
            Some(Mode::AlwaysOn)
        );
        assert_eq!(
            normalize_dynamic_workflow_mode(Some(&json!("AlwaysOn"))),
            None
        );
        assert_eq!(normalize_dynamic_workflow_mode(None), None);
        assert_eq!(normalize_dynamic_workflow_mode(Some(&json!(true))), None);
    }

    fn offer(mode: Mode) -> DynamicWorkflowClientConfig {
        create_dynamic_workflow_client_config(mode, Source::Remote)
    }

    // DWG-18: the server only gives the default; the user's explicit choice always wins.
    #[test]
    fn the_user_choice_replaces_the_offered_mode() {
        assert_eq!(
            json_of(apply_dynamic_workflow_user_mode(
                &offer(Mode::OnDemand),
                Some(&json!("alwaysOn"))
            )),
            snapshot(
                Mode::AlwaysOn,
                Source::Remote,
                Mode::OnDemand,
                Some(Mode::AlwaysOn)
            )
        );
        assert_eq!(
            json_of(apply_dynamic_workflow_user_mode(
                &offer(Mode::AlwaysOn),
                Some(&json!("disabled"))
            )),
            snapshot(
                Mode::Disabled,
                Source::Remote,
                Mode::AlwaysOn,
                Some(Mode::Disabled)
            )
        );
        assert_eq!(
            json_of(apply_dynamic_workflow_user_mode(
                &offer(Mode::Disabled),
                Some(&json!("alwaysOn"))
            )),
            snapshot(
                Mode::AlwaysOn,
                Source::Remote,
                Mode::Disabled,
                Some(Mode::AlwaysOn)
            )
        );
        let applied = apply_dynamic_workflow_user_mode(
            &create_dynamic_workflow_client_config(Mode::Disabled, Source::Default),
            Some(&json!("onDemand")),
        );
        assert_eq!(applied.mode, Mode::OnDemand);
        assert!(applied.enabled);
        assert_eq!(applied.source, Source::Default);
        assert_eq!(applied.user_mode, Some(Mode::OnDemand));
    }

    #[test]
    fn no_choice_or_an_invalid_choice_keeps_the_offer() {
        let choices = [
            None,
            Some(json!(null)),
            Some(json!("")),
            Some(json!("bogus")),
            Some(json!(1)),
        ];
        for choice in choices {
            assert_eq!(
                apply_dynamic_workflow_user_mode(&offer(Mode::OnDemand), choice.as_ref()),
                offer(Mode::OnDemand),
                "{choice:?}"
            );
        }
    }

    #[test]
    fn reapplying_derives_from_the_offer_only() {
        let applied =
            apply_dynamic_workflow_user_mode(&offer(Mode::AlwaysOn), Some(&json!("disabled")));
        assert_eq!(
            apply_dynamic_workflow_user_mode(&applied, None),
            offer(Mode::AlwaysOn)
        );
        assert_eq!(
            apply_dynamic_workflow_user_mode(&applied, Some(&json!("onDemand"))).mode,
            Mode::OnDemand
        );
        let remote = json!({"mode": "alwaysOn"});
        let env = [(ZCODE_DYNAMIC_WORKFLOW_MODE_ENV, Some("onDemand"))];
        let user = json!("disabled");
        assert_eq!(
            json_of(resolve_dynamic_workflow_client_config(
                DynamicWorkflowResolveInput {
                    remote: Some(&remote),
                    env: Some(&env),
                    user_mode: Some(&user),
                }
            )),
            snapshot(
                Mode::Disabled,
                Source::Override,
                Mode::OnDemand,
                Some(Mode::Disabled)
            )
        );
    }

    #[test]
    fn reads_the_offered_mode_and_ignores_legacy_snapshots() {
        let applied =
            apply_dynamic_workflow_user_mode(&offer(Mode::AlwaysOn), Some(&json!("disabled")));
        let as_json = serde_json::to_value(applied).expect("serializes");
        assert_eq!(
            read_dynamic_workflow_offered_mode(&as_json),
            Some(Mode::AlwaysOn)
        );
        let disabled = serde_json::to_value(offer(Mode::Disabled)).expect("serializes");
        assert_eq!(
            read_dynamic_workflow_offered_mode(&disabled),
            Some(Mode::Disabled)
        );
        let legacy = json!({"mode": "alwaysOn", "enabled": true, "source": "remote"});
        assert_eq!(read_dynamic_workflow_offered_mode(&legacy), None);
        let unknown = json!({
            "mode": "alwaysOn", "enabled": true, "source": "remote", "offeredMode": "sometimes"
        });
        assert_eq!(read_dynamic_workflow_offered_mode(&unknown), None);
    }
}
