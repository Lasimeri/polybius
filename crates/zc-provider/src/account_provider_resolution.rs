//! Port of `packages/provider/src/account-provider-resolution.ts`: turning account connection
//! results into the account provider overlay and the account states.
//!
//! Differences from the TypeScript:
//! - `AccountProviderConnectionResult` (common fields intersected with a union on `status`) is
//!   one struct: `models` belongs to `available` / `pending`, `unavailable_reason` to
//!   `unavailable` (and is ignored for the other statuses, as the TypeScript type forbids it).
//! - The connection resolver is a blocking closure taking a cancel token; thrown `Error`s are
//!   [`ProviderConfigError::Failed`] with the same messages.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use zc_json::Maybe;
use zc_json::number::is_js_whitespace;
use zc_rt::CancelToken;

use crate::account_provider_service::{
    AccountProviderResolution, AccountProviderResolveInput, AccountProviderResolver,
};
use crate::account_provider_state::{
    AccountProviderAvailability, AccountProviderState, AccountProviderStates,
    AccountProviderUnavailableReason,
};
use crate::config::provider_config::{
    ProviderAccessConfig, ProviderConfig, ProviderConfigMap, ZhipuAccountAccessConfig,
    ZhipuAccountAccessConfigInput, ZhipuAccountMode,
};
use crate::config::schema_validation::ProviderConfigError;

/// The outcome of one account connection query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountProviderConnectionResult {
    /// After an account or organization identity change the old snapshot must not be reused;
    /// only used by this round, never written to the configuration.
    pub reset_previous: Option<bool>,
    /// A derived execution entry owns no entitlement of its own and inherits the final
    /// entitlement of this parent provider when published.
    pub entitlement_source_provider_id: Option<String>,
    /// Whether the connection is the current one.
    pub current: Option<bool>,
    /// The identity of the connection.
    pub connection_key: Option<String>,
    /// Unix seconds.
    pub effective_at: Option<i64>,
    /// The provider.
    pub provider_id: String,
    /// The connection status.
    pub status: AccountProviderAvailability,
    /// The entitled models (`available` / `pending` only).
    pub models: Option<Vec<String>>,
    /// Why the account is unavailable (`unavailable` only; `unknown` means the reason could not
    /// be determined this round).
    pub unavailable_reason: Option<AccountProviderUnavailableReason>,
}

impl AccountProviderConnectionResult {
    /// A result with only a provider and a status.
    pub fn new(provider_id: impl Into<String>, status: AccountProviderAvailability) -> Self {
        AccountProviderConnectionResult {
            reset_previous: None,
            entitlement_source_provider_id: None,
            current: None,
            connection_key: None,
            effective_at: None,
            provider_id: provider_id.into(),
            status,
            models: None,
            unavailable_reason: None,
        }
    }
}

/// What [`resolve_account_provider_configs`] reads.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolveAccountProviderConfigsInput {
    /// The configured (Built-in) providers.
    pub configured_providers: ProviderConfigMap,
    /// The overlays of the last published snapshot.
    pub previous_providers: ProviderConfigMap,
    /// The connection results of this round.
    pub connections: Vec<AccountProviderConnectionResult>,
}

/// What the connection resolver receives (the resolve input without the previous providers).
#[derive(Debug, Clone, PartialEq)]
pub struct AccountProviderConnectionResolveInput {
    /// The Built-in revision.
    pub config_revision: String,
    /// The configured (Built-in) providers.
    pub configured_providers: ProviderConfigMap,
    /// The states of the last published snapshot.
    pub previous_states: Option<AccountProviderStates>,
    /// Why this round runs.
    pub reasons: Option<Vec<String>>,
}

/// The injected connection queries.
pub type AccountProviderConnectionResolver = Arc<
    dyn Fn(
            &AccountProviderConnectionResolveInput,
            &CancelToken,
        ) -> Result<Vec<AccountProviderConnectionResult>, ProviderConfigError>
        + Send
        + Sync,
>;

/// An account resolver built on connection queries.
pub fn create_account_provider_config_resolver(
    resolve_connections: AccountProviderConnectionResolver,
) -> AccountProviderResolver {
    Arc::new(
        move |input: &AccountProviderResolveInput, cancel: &CancelToken| {
            let connections = resolve_connections(
                &AccountProviderConnectionResolveInput {
                    config_revision: input.config_revision.clone(),
                    configured_providers: input.configured_providers.clone(),
                    previous_states: None,
                    reasons: Some(input.reasons.clone().unwrap_or_default()),
                },
                cancel,
            )?;
            let providers =
                resolve_account_provider_configs(&ResolveAccountProviderConfigsInput {
                    configured_providers: input.configured_providers.clone(),
                    previous_providers: input.previous_providers.clone(),
                    connections: connections.clone(),
                })?;
            let connection_by_provider_id =
                index_connections(&input.configured_providers, &connections)?;
            let mut states = AccountProviderStates::new();
            for connection in &connections {
                resolve_state(
                    connection,
                    input,
                    &providers,
                    &connection_by_provider_id,
                    &mut states,
                );
            }
            Ok(AccountProviderResolution { providers, states })
        },
    )
}

fn resolve_state(
    connection: &AccountProviderConnectionResult,
    input: &AccountProviderResolveInput,
    providers: &ProviderConfigMap,
    connection_by_provider_id: &HashMap<String, AccountProviderConnectionResult>,
    states: &mut AccountProviderStates,
) -> AccountProviderState {
    if let Some(existing) = states.get(&connection.provider_id) {
        return existing.clone();
    }
    let previous = if connection.reset_previous == Some(true) {
        None
    } else {
        input
            .previous_states
            .as_ref()
            .and_then(|states| states.get(&connection.provider_id))
            .cloned()
    };
    let source_connection = connection
        .entitlement_source_provider_id
        .as_ref()
        .filter(|id| !id.is_empty())
        .and_then(|id| connection_by_provider_id.get(id));
    // Root cause of a bug: a derived entry used to consume the raw availability of its parent
    // and judged `unknown` as unentitled, while the parent kept its last-known-good here, so the
    // registry state split within one round. A derived state must read the final published
    // fact of the parent (after identity isolation and last-known-good) and keep no second
    // entitlement judgement.
    let inherited_state = source_connection
        .map(|source| resolve_state(source, input, providers, connection_by_provider_id, states));
    let unknown = connection.status == AccountProviderAvailability::Unknown;
    // `unknown` only keeps the last displayed facts; `current` always comes from this round's
    // choice and must never revive an old connection.
    let unavailable_reason = match (&inherited_state, &previous) {
        (Some(inherited), _) => inherited.unavailable_reason,
        (None, Some(previous)) if unknown => previous.unavailable_reason,
        _ if connection.status == AccountProviderAvailability::Unavailable => {
            connection.unavailable_reason
        }
        _ => None,
    };
    let availability = match (&inherited_state, &previous) {
        (Some(inherited), _) => {
            if inherited.entitled {
                AccountProviderAvailability::Available
            } else {
                AccountProviderAvailability::Unavailable
            }
        }
        (None, Some(previous)) if unknown => previous.availability,
        _ => connection.status,
    };
    let entitled = providers
        .get(&connection.provider_id)
        .and_then(ProviderConfig::zhipu_account_access)
        .is_some_and(|access| access.entitled == Maybe::Value(true));
    let mut state = match (&previous, &inherited_state) {
        (Some(previous), None) if unknown => previous.clone(),
        _ => AccountProviderState {
            availability,
            entitled,
            unavailable_reason: None,
            current: None,
            connection_key: None,
            effective_at: None,
        },
    };
    state.availability = availability;
    state.entitled = entitled;
    if unavailable_reason.is_some() {
        state.unavailable_reason = unavailable_reason;
    }
    if connection.current.is_some() {
        state.current = connection.current;
    }
    state.connection_key = connection.connection_key.clone();
    if connection.effective_at.is_some() {
        state.effective_at = connection.effective_at;
    }
    states.insert(connection.provider_id.clone(), state.clone());
    state
}

/// Turns account connection results into the third-layer account provider configuration the
/// registry uses.
pub fn resolve_account_provider_configs(
    input: &ResolveAccountProviderConfigsInput,
) -> Result<ProviderConfigMap, ProviderConfigError> {
    let connection_by_provider_id =
        index_connections(&input.configured_providers, &input.connections)?;
    let mut resolver = OverlayResolver {
        input,
        connection_by_provider_id: &connection_by_provider_id,
        resolved_by_provider_id: HashMap::new(),
        resolving: HashSet::new(),
    };
    let mut resolved: Vec<(String, ProviderConfig)> = Vec::new();
    for (provider_id, configured) in input.configured_providers.entries() {
        if configured.zhipu_account_access().is_none() {
            continue;
        }
        if let Some(provider) = resolver.resolve_provider(&provider_id)? {
            resolved.push((provider_id, provider));
        }
    }
    ProviderConfigMap::from_entries(resolved)
}

struct OverlayResolver<'a> {
    input: &'a ResolveAccountProviderConfigsInput,
    connection_by_provider_id: &'a HashMap<String, AccountProviderConnectionResult>,
    resolved_by_provider_id: HashMap<String, ProviderConfig>,
    resolving: HashSet<String>,
}

impl OverlayResolver<'_> {
    fn resolve_provider(
        &mut self,
        provider_id: &str,
    ) -> Result<Option<ProviderConfig>, ProviderConfigError> {
        if let Some(existing) = self.resolved_by_provider_id.get(provider_id) {
            return Ok(Some(existing.clone()));
        }
        let Some(configured) = self.input.configured_providers.get(provider_id) else {
            return Ok(None);
        };
        let Some(configured_access) = configured.zhipu_account_access() else {
            return Ok(None);
        };
        if self.resolving.contains(provider_id) {
            return Err(ProviderConfigError::Failed(format!(
                "Account Provider 权益继承存在循环: {provider_id}"
            )));
        }
        self.resolving.insert(provider_id.to_string());
        let connection = self
            .connection_by_provider_id
            .get(provider_id)
            .cloned()
            .unwrap_or_else(|| {
                AccountProviderConnectionResult::new(
                    provider_id,
                    AccountProviderAvailability::Unknown,
                )
            });
        let source_id = connection
            .entitlement_source_provider_id
            .clone()
            .filter(|id| !id.is_empty());
        let resolved = if let Some(source_id) = source_id {
            let source = self.resolve_provider(&source_id)?;
            // A derived entry only inherits the parent's final overlay of this round. The
            // parent's `unknown` already applied last-known-good in the ordinary branch above;
            // when the parent's identity changed, `resetPrevious` cleared the old entitlement
            // first, so no old team comes back here.
            create_entitlement_overlay(source.as_ref().is_some_and(|source| {
                source
                    .zhipu_account_access()
                    .is_some_and(|access| access.entitled == Maybe::Value(true))
            }))
        } else {
            match connection.status {
                AccountProviderAvailability::Available | AccountProviderAvailability::Pending => {
                    let available = connection.status == AccountProviderAvailability::Available;
                    if configured_access.mode == Maybe::Value(ZhipuAccountMode::StartPlan) {
                        ProviderConfig {
                            // An explicitly empty model list is this round's authoritative
                            // result; a stale old allow list must not stay.
                            access: Maybe::Value(entitlement_access(available)),
                            builtin_model_ids: Maybe::Value(normalize_model_ids(
                                connection.models.as_deref(),
                            )),
                            ..ProviderConfig::empty()
                        }
                    } else {
                        create_entitlement_overlay(available)
                    }
                }
                AccountProviderAvailability::Unavailable => create_entitlement_overlay(false),
                AccountProviderAvailability::Unknown => {
                    let previous = if connection.reset_previous == Some(true) {
                        None
                    } else {
                        self.input.previous_providers.get(provider_id).cloned()
                    };
                    previous.unwrap_or_else(|| create_entitlement_overlay(false))
                }
            }
        };
        self.resolving.remove(provider_id);
        self.resolved_by_provider_id
            .insert(provider_id.to_string(), resolved.clone());
        Ok(Some(resolved))
    }
}

fn entitlement_access(entitled: bool) -> ProviderAccessConfig {
    ProviderAccessConfig::ZhipuAccount(ZhipuAccountAccessConfig::new(
        ZhipuAccountAccessConfigInput {
            entitled: Maybe::Value(entitled),
            ..ZhipuAccountAccessConfigInput::default()
        },
    ))
}

fn create_entitlement_overlay(entitled: bool) -> ProviderConfig {
    ProviderConfig {
        access: Maybe::Value(entitlement_access(entitled)),
        ..ProviderConfig::empty()
    }
}

fn index_connections(
    configured_providers: &ProviderConfigMap,
    connections: &[AccountProviderConnectionResult],
) -> Result<HashMap<String, AccountProviderConnectionResult>, ProviderConfigError> {
    let mut result: HashMap<String, AccountProviderConnectionResult> = HashMap::new();
    for connection in connections {
        let provider_id = &connection.provider_id;
        if result.contains_key(provider_id) {
            return Err(ProviderConfigError::Failed(format!(
                "重复 Account Provider 连接结果: {provider_id}"
            )));
        }
        let Some(configured) = configured_providers.get(provider_id) else {
            return Err(ProviderConfigError::Failed(format!(
                "Account 连接指向未配置 Provider: {provider_id}"
            )));
        };
        if !is_account_constrained_provider(configured) {
            return Err(ProviderConfigError::Failed(format!(
                "Account 连接指向非 Account Provider: {provider_id}"
            )));
        }
        let source_id = connection.entitlement_source_provider_id.as_deref();
        if source_id == Some(provider_id.as_str()) {
            return Err(ProviderConfigError::Failed(format!(
                "Account Provider 不能继承自身权益: {provider_id}"
            )));
        }
        if let Some(source_id) = source_id.filter(|id| !id.is_empty())
            && configured_providers.get(source_id).is_none()
        {
            return Err(ProviderConfigError::Failed(format!(
                "Account Provider 权益母体未配置: {provider_id} -> {source_id}"
            )));
        }
        result.insert(provider_id.clone(), connection.clone());
    }
    Ok(result)
}

fn is_account_constrained_provider(config: &ProviderConfig) -> bool {
    config.zhipu_account_access().is_some()
}

fn normalize_model_ids(values: Option<&[String]>) -> Vec<String> {
    values
        .unwrap_or_default()
        .iter()
        .map(|value| value.trim_matches(is_js_whitespace))
        .filter(|model_id| !model_id.is_empty())
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::provider_config::{ZhipuAccountAccessConfigInput, ZhipuAccountType};

    fn account(mode: ZhipuAccountMode) -> ProviderConfig {
        ProviderConfig {
            access: Maybe::Value(ProviderAccessConfig::ZhipuAccount(
                ZhipuAccountAccessConfig::new(ZhipuAccountAccessConfigInput {
                    account_type: Maybe::Value(ZhipuAccountType::Zai),
                    mode: Maybe::Value(mode),
                    entitled: Maybe::Absent,
                }),
            )),
            ..ProviderConfig::empty()
        }
    }

    fn configured() -> ProviderConfigMap {
        ProviderConfigMap::from_entries([
            ("start".to_string(), account(ZhipuAccountMode::StartPlan)),
            (
                "team".to_string(),
                account(ZhipuAccountMode::TeamCodingPlan),
            ),
            (
                "derived".to_string(),
                account(ZhipuAccountMode::TeamCodingPlan),
            ),
            ("api".to_string(), ProviderConfig::empty()),
        ])
        .expect("unique ids")
    }

    fn entitled_of(map: &ProviderConfigMap, id: &str) -> Option<Maybe<bool>> {
        map.get(id)
            .and_then(ProviderConfig::zhipu_account_access)
            .map(|access| access.entitled)
    }

    #[test]
    fn overlays_follow_status_and_inheritance() {
        let mut start =
            AccountProviderConnectionResult::new("start", AccountProviderAvailability::Available);
        start.models = Some(vec![" glm-5 ".to_string(), " ".to_string()]);
        let team =
            AccountProviderConnectionResult::new("team", AccountProviderAvailability::Unavailable);
        let mut derived =
            AccountProviderConnectionResult::new("derived", AccountProviderAvailability::Available);
        derived.entitlement_source_provider_id = Some("team".to_string());
        let map = resolve_account_provider_configs(&ResolveAccountProviderConfigsInput {
            configured_providers: configured(),
            previous_providers: ProviderConfigMap::empty(),
            connections: vec![start, team, derived],
        })
        .expect("connections resolve");
        assert_eq!(map.keys(), ["start", "team", "derived"]);
        assert_eq!(
            map.get("start")
                .map(|config| config.builtin_model_ids.clone()),
            Some(Maybe::Value(vec!["glm-5".to_string()]))
        );
        assert_eq!(entitled_of(&map, "start"), Some(Maybe::Value(true)));
        assert_eq!(entitled_of(&map, "team"), Some(Maybe::Value(false)));
        assert_eq!(entitled_of(&map, "derived"), Some(Maybe::Value(false)));
    }

    #[test]
    fn invalid_connections_are_refused() {
        let cases = [
            (
                vec![AccountProviderConnectionResult::new(
                    "api",
                    AccountProviderAvailability::Available,
                )],
                "Account 连接指向非 Account Provider: api",
            ),
            (
                vec![AccountProviderConnectionResult::new(
                    "ghost",
                    AccountProviderAvailability::Available,
                )],
                "Account 连接指向未配置 Provider: ghost",
            ),
            (
                vec![
                    AccountProviderConnectionResult::new(
                        "team",
                        AccountProviderAvailability::Unknown,
                    ),
                    AccountProviderConnectionResult::new(
                        "team",
                        AccountProviderAvailability::Unknown,
                    ),
                ],
                "重复 Account Provider 连接结果: team",
            ),
        ];
        for (connections, message) in cases {
            let error = resolve_account_provider_configs(&ResolveAccountProviderConfigsInput {
                configured_providers: configured(),
                previous_providers: ProviderConfigMap::empty(),
                connections,
            })
            .expect_err("the connections are refused");
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn states_inherit_the_parent_and_unknown_keeps_previous_facts() {
        let mut previous = AccountProviderStates::new();
        previous.insert(
            "team",
            AccountProviderState {
                availability: AccountProviderAvailability::Available,
                entitled: true,
                unavailable_reason: None,
                current: Some(true),
                connection_key: Some("old".to_string()),
                effective_at: Some(10),
            },
        );
        let previous_providers = ProviderConfigMap::from_entries([(
            "team".to_string(),
            create_entitlement_overlay(true),
        )])
        .expect("unique ids");
        let mut derived =
            AccountProviderConnectionResult::new("derived", AccountProviderAvailability::Available);
        derived.entitlement_source_provider_id = Some("team".to_string());
        let resolver = create_account_provider_config_resolver(Arc::new(
            move |_: &AccountProviderConnectionResolveInput, _: &CancelToken| {
                Ok(vec![
                    derived.clone(),
                    AccountProviderConnectionResult::new(
                        "team",
                        AccountProviderAvailability::Unknown,
                    ),
                ])
            },
        ));
        let resolution = resolver(
            &AccountProviderResolveInput {
                config_revision: "b1".to_string(),
                configured_providers: configured(),
                previous_providers,
                previous_states: Some(previous),
                reasons: None,
            },
            &CancelToken::new(),
        )
        .expect("the round resolves");
        assert_eq!(
            resolution
                .states
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            ["team", "derived"]
        );
        let team = resolution.states.get("team").expect("team has a state");
        assert_eq!(team.availability, AccountProviderAvailability::Available);
        assert!(team.entitled);
        assert_eq!(team.connection_key, None);
        assert_eq!(team.effective_at, Some(10));
        let derived = resolution
            .states
            .get("derived")
            .expect("derived has a state");
        assert_eq!(derived.availability, AccountProviderAvailability::Available);
        assert!(derived.entitled);
    }
}
