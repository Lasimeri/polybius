//! Port of `packages/services/src/plugins/pluginManagement.ts` (121 lines): the thin service behind
//! the plugin page of the settings.
//!
//! The interface once took the agent service itself, and the words of the `plugins/*` protocol lay
//! scattered over its screens. With this service the screens depend on one contract, and the
//! protocol's words are used in one place, the implementation. The facts about plugins live in the
//! agent process; the implementation asks it over the agent protocol. This is not the retired
//! `IPluginsService`, whose methods name a plugin in another way.
//!
//! "Telemetry" is here the caller's description of where a change came from (lines 98, 117 and 118
//! of the original): [`with_plugin_telemetry`] writes it into the parameters of a call, and nothing
//! is sent.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.
//!
//! Difference: the original wraps the service in a proxy that finds the ten changing methods by
//! their names; here the wrapper implements the trait and names each of its 18 methods.
//!
//! Proven by the 36 `plugin` rows, the `plugin-event` row and the `descriptor` row of
//! lanes/t26/group_three_probe.out, written by the original.

use std::sync::Arc;

use zc_rpc::foundation::Event;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::zcode_protocol::index::{
    ZCodePluginOperationProgressNotification, ZCodePluginsCancelOperationResult,
    ZCodePluginsConfigureResult, ZCodePluginsDescribeResult, ZCodePluginsInstallResult,
    ZCodePluginsListResult, ZCodePluginsMarketplaceMutationResult, ZCodePluginsOverviewResult,
    ZCodePluginsReferenceCatalogResult, ZCodePluginsResolveSuggestedReferenceResult,
    ZCodePluginsRestoreBuiltinResult, ZCodePluginsSetEnabledResult, ZCodePluginsUninstallResult,
    ZCodePluginsValidateResult,
};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};
use crate::zcode_agent::zcode_agent_plugin_params::{
    ZCodeAgentAddPluginMarketplaceParams, ZCodeAgentCancelPluginOperationParams,
    ZCodeAgentConfigurePluginParams, ZCodeAgentDescribePluginParams, ZCodeAgentInstallPluginParams,
    ZCodeAgentPluginMutationTarget, ZCodeAgentPluginMutationTelemetry,
    ZCodeAgentPluginReferenceCatalogParams, ZCodeAgentPluginViewParams,
    ZCodeAgentRemovePluginMarketplaceParams, ZCodeAgentResetPluginConfigParams,
    ZCodeAgentResolveSuggestedPluginReferenceParams, ZCodeAgentRestoreBuiltinPluginParams,
    ZCodeAgentSetPluginEnabledParams, ZCodeAgentUninstallPluginParams,
    ZCodeAgentUpdatePluginMarketplaceParams, ZCodeAgentUpdatePluginParams,
    ZCodeAgentValidatePluginParams,
};

/// Reads and changes the plugins of a workspace.
pub trait IPluginManagementService: Send + Sync {
    fn list_plugins(
        &self,
        params: &ZCodeAgentPluginViewParams,
    ) -> Result<ZCodePluginsListResult, SharedError>;

    /// The catalog of plugins a conversation can name: with a session the session's own frozen
    /// catalog, without one the workspace's current catalog. The implementation asks the
    /// workspace's agent client, not the separate process of the plugin management.
    fn get_plugin_reference_catalog(
        &self,
        params: &ZCodeAgentPluginReferenceCatalogParams,
    ) -> Result<ZCodePluginsReferenceCatalogResult, SharedError>;

    fn resolve_suggested_plugin_reference(
        &self,
        params: &ZCodeAgentResolveSuggestedPluginReferenceParams,
    ) -> Result<ZCodePluginsResolveSuggestedReferenceResult, SharedError>;

    /// The progress of one operation.
    fn on_dynamic_plugin_operation_progress(
        &self,
        operation_id: &str,
    ) -> Event<ZCodePluginOperationProgressNotification>;

    fn get_plugins_overview(
        &self,
        params: &ZCodeAgentPluginViewParams,
    ) -> Result<ZCodePluginsOverviewResult, SharedError>;

    fn add_plugin_marketplace(
        &self,
        params: &ZCodeAgentAddPluginMarketplaceParams,
    ) -> Result<ZCodePluginsMarketplaceMutationResult, SharedError>;

    fn remove_plugin_marketplace(
        &self,
        params: &ZCodeAgentRemovePluginMarketplaceParams,
    ) -> Result<ZCodePluginsMarketplaceMutationResult, SharedError>;

    fn update_plugin_marketplace(
        &self,
        params: &ZCodeAgentUpdatePluginMarketplaceParams,
    ) -> Result<ZCodePluginsMarketplaceMutationResult, SharedError>;

    fn install_plugin(
        &self,
        params: &ZCodeAgentInstallPluginParams,
    ) -> Result<ZCodePluginsInstallResult, SharedError>;

    fn cancel_plugin_operation(
        &self,
        params: &ZCodeAgentCancelPluginOperationParams,
    ) -> Result<ZCodePluginsCancelOperationResult, SharedError>;

    fn uninstall_plugin(
        &self,
        params: &ZCodeAgentUninstallPluginParams,
    ) -> Result<ZCodePluginsUninstallResult, SharedError>;

    fn update_plugin(
        &self,
        params: &ZCodeAgentUpdatePluginParams,
    ) -> Result<ZCodePluginsInstallResult, SharedError>;

    fn restore_builtin_plugin(
        &self,
        params: &ZCodeAgentRestoreBuiltinPluginParams,
    ) -> Result<ZCodePluginsRestoreBuiltinResult, SharedError>;

    fn configure_plugin(
        &self,
        params: &ZCodeAgentConfigurePluginParams,
    ) -> Result<ZCodePluginsConfigureResult, SharedError>;

    fn reset_plugin_config(
        &self,
        params: &ZCodeAgentResetPluginConfigParams,
    ) -> Result<ZCodePluginsConfigureResult, SharedError>;

    fn validate_plugin(
        &self,
        params: &ZCodeAgentValidatePluginParams,
    ) -> Result<ZCodePluginsValidateResult, SharedError>;

    fn describe_plugin(
        &self,
        params: &ZCodeAgentDescribePluginParams,
    ) -> Result<ZCodePluginsDescribeResult, SharedError>;

    fn set_plugin_enabled(
        &self,
        params: &ZCodeAgentSetPluginEnabledParams,
    ) -> Result<ZCodePluginsSetEnabledResult, SharedError>;
}

pub const I_PLUGIN_MANAGEMENT_SERVICE: ServiceDescriptor<dyn IPluginManagementService> =
    create_service_descriptor(ServiceChannels::PluginManagement.as_str());

/// The same service for one entry of the interface: every change it is asked for carries this
/// description of where it came from, in place of the caller's own.
pub fn with_plugin_telemetry(
    service: Arc<dyn IPluginManagementService>,
    telemetry: ZCodeAgentPluginMutationTelemetry,
) -> Arc<dyn IPluginManagementService> {
    Arc::new(DescribedPluginManagement { service, telemetry })
}

struct DescribedPluginManagement {
    service: Arc<dyn IPluginManagementService>,
    telemetry: ZCodeAgentPluginMutationTelemetry,
}

impl DescribedPluginManagement {
    fn describe(&self, target: &mut ZCodeAgentPluginMutationTarget) {
        target.telemetry = Some(self.telemetry);
    }
}

impl IPluginManagementService for DescribedPluginManagement {
    fn list_plugins(
        &self,
        params: &ZCodeAgentPluginViewParams,
    ) -> Result<ZCodePluginsListResult, SharedError> {
        self.service.list_plugins(params)
    }

    fn get_plugin_reference_catalog(
        &self,
        params: &ZCodeAgentPluginReferenceCatalogParams,
    ) -> Result<ZCodePluginsReferenceCatalogResult, SharedError> {
        self.service.get_plugin_reference_catalog(params)
    }

    fn resolve_suggested_plugin_reference(
        &self,
        params: &ZCodeAgentResolveSuggestedPluginReferenceParams,
    ) -> Result<ZCodePluginsResolveSuggestedReferenceResult, SharedError> {
        self.service.resolve_suggested_plugin_reference(params)
    }

    fn on_dynamic_plugin_operation_progress(
        &self,
        operation_id: &str,
    ) -> Event<ZCodePluginOperationProgressNotification> {
        self.service
            .on_dynamic_plugin_operation_progress(operation_id)
    }

    fn get_plugins_overview(
        &self,
        params: &ZCodeAgentPluginViewParams,
    ) -> Result<ZCodePluginsOverviewResult, SharedError> {
        self.service.get_plugins_overview(params)
    }

    fn add_plugin_marketplace(
        &self,
        params: &ZCodeAgentAddPluginMarketplaceParams,
    ) -> Result<ZCodePluginsMarketplaceMutationResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.add_plugin_marketplace(&params)
    }

    fn remove_plugin_marketplace(
        &self,
        params: &ZCodeAgentRemovePluginMarketplaceParams,
    ) -> Result<ZCodePluginsMarketplaceMutationResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.remove_plugin_marketplace(&params)
    }

    fn update_plugin_marketplace(
        &self,
        params: &ZCodeAgentUpdatePluginMarketplaceParams,
    ) -> Result<ZCodePluginsMarketplaceMutationResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.update_plugin_marketplace(&params)
    }

    fn install_plugin(
        &self,
        params: &ZCodeAgentInstallPluginParams,
    ) -> Result<ZCodePluginsInstallResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.install_plugin(&params)
    }

    fn cancel_plugin_operation(
        &self,
        params: &ZCodeAgentCancelPluginOperationParams,
    ) -> Result<ZCodePluginsCancelOperationResult, SharedError> {
        self.service.cancel_plugin_operation(params)
    }

    fn uninstall_plugin(
        &self,
        params: &ZCodeAgentUninstallPluginParams,
    ) -> Result<ZCodePluginsUninstallResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.uninstall_plugin(&params)
    }

    fn update_plugin(
        &self,
        params: &ZCodeAgentUpdatePluginParams,
    ) -> Result<ZCodePluginsInstallResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.update_plugin(&params)
    }

    fn restore_builtin_plugin(
        &self,
        params: &ZCodeAgentRestoreBuiltinPluginParams,
    ) -> Result<ZCodePluginsRestoreBuiltinResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.restore_builtin_plugin(&params)
    }

    fn configure_plugin(
        &self,
        params: &ZCodeAgentConfigurePluginParams,
    ) -> Result<ZCodePluginsConfigureResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.configure_plugin(&params)
    }

    fn reset_plugin_config(
        &self,
        params: &ZCodeAgentResetPluginConfigParams,
    ) -> Result<ZCodePluginsConfigureResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.reset_plugin_config(&params)
    }

    fn validate_plugin(
        &self,
        params: &ZCodeAgentValidatePluginParams,
    ) -> Result<ZCodePluginsValidateResult, SharedError> {
        self.service.validate_plugin(params)
    }

    fn describe_plugin(
        &self,
        params: &ZCodeAgentDescribePluginParams,
    ) -> Result<ZCodePluginsDescribeResult, SharedError> {
        self.service.describe_plugin(params)
    }

    fn set_plugin_enabled(
        &self,
        params: &ZCodeAgentSetPluginEnabledParams,
    ) -> Result<ZCodePluginsSetEnabledResult, SharedError> {
        let mut params = params.clone();
        self.describe(&mut params.target);
        self.service.set_plugin_enabled(&params)
    }
}

#[cfg(test)]
mod tests {
    use std::any::Any;
    use std::sync::Mutex;

    use serde_json::{Map, Value};
    use zc_rpc::foundation::Emitter;
    use zc_shared::zcode_protocol::index::ZCodePluginOperationProgressState;
    use zc_shared::zcode_protocol_legacy_types::ZCodeDeliveryKind;
    use zc_shared::zcode_protocol_v4::transport::V4ClientMode;

    use super::*;
    use crate::zcode_agent::zcode_agent_plugin_params::{
        ZCodeAgentPluginMutationClientKind, ZCodeAgentPluginMutationEntry,
        ZCodeAgentPluginMutationTrigger, ZCodeAgentWorkspaceTarget,
    };

    const RECORD: &str = include_str!("../../../../lanes/t26/group_three_probe.out");

    /// One call as the inner service saw it: the method's name in the original, the description,
    /// and the parameters without it. The options of a plugin can hold its key, so the parameters
    /// are compared as values and never formatted.
    #[derive(Clone)]
    struct Call {
        method: &'static str,
        telemetry: Option<ZCodeAgentPluginMutationTelemetry>,
        rest: Arc<dyn Any + Send + Sync>,
    }

    /// Whether the inner service was handed these parameters.
    type SameAsGiven = Box<dyn Fn(&dyn Any) -> bool>;

    fn same_as<T: PartialEq + 'static>(given: T) -> SameAsGiven {
        Box::new(move |seen| seen.downcast_ref::<T>() == Some(&given))
    }

    /// Notes what it is handed. It answers an error that names the method; where `fails` is not
    /// set, an install and a cancellation answer a value.
    struct Inner {
        fails: bool,
        calls: Mutex<Vec<Call>>,
        progress: Emitter<ZCodePluginOperationProgressNotification>,
    }

    impl Inner {
        fn new(fails: bool) -> Arc<Self> {
            Arc::new(Inner {
                fails,
                calls: Mutex::new(Vec::new()),
                progress: Emitter::new(),
            })
        }

        fn note(
            &self,
            method: &'static str,
            telemetry: Option<ZCodeAgentPluginMutationTelemetry>,
            rest: impl Any + Send + Sync,
        ) -> SharedError {
            self.calls.lock().expect("the calls").push(Call {
                method,
                telemetry,
                rest: Arc::new(rest),
            });
            SharedError::message(format!("inner {method}"))
        }
    }

    /// A call without a description.
    macro_rules! reading {
        ($self:ident, $method:literal, $params:ident) => {
            Err($self.note($method, None, $params.clone()))
        };
    }

    /// A call that can carry one.
    macro_rules! changing {
        ($self:ident, $method:literal, $params:ident) => {{
            let mut rest = $params.clone();
            let telemetry = rest.target.telemetry.take();
            Err($self.note($method, telemetry, rest))
        }};
    }

    fn installed() -> ZCodePluginsInstallResult {
        ZCodePluginsInstallResult {
            installed_plugins: Vec::new(),
            dependency_closure: vec!["own answer".to_owned()],
            diagnostics: Vec::new(),
        }
    }

    fn cancelled() -> ZCodePluginsCancelOperationResult {
        ZCodePluginsCancelOperationResult {
            operation_id: "own answer".to_owned(),
            cancelled: true,
        }
    }

    impl IPluginManagementService for Inner {
        fn list_plugins(
            &self,
            params: &ZCodeAgentPluginViewParams,
        ) -> Result<ZCodePluginsListResult, SharedError> {
            reading!(self, "listPlugins", params)
        }

        fn get_plugin_reference_catalog(
            &self,
            params: &ZCodeAgentPluginReferenceCatalogParams,
        ) -> Result<ZCodePluginsReferenceCatalogResult, SharedError> {
            reading!(self, "getPluginReferenceCatalog", params)
        }

        fn resolve_suggested_plugin_reference(
            &self,
            params: &ZCodeAgentResolveSuggestedPluginReferenceParams,
        ) -> Result<ZCodePluginsResolveSuggestedReferenceResult, SharedError> {
            reading!(self, "resolveSuggestedPluginReference", params)
        }

        fn on_dynamic_plugin_operation_progress(
            &self,
            operation_id: &str,
        ) -> Event<ZCodePluginOperationProgressNotification> {
            let method = "onDynamicPluginOperationProgress";
            self.note(method, None, operation_id.to_owned());
            self.progress.event()
        }

        fn get_plugins_overview(
            &self,
            params: &ZCodeAgentPluginViewParams,
        ) -> Result<ZCodePluginsOverviewResult, SharedError> {
            reading!(self, "getPluginsOverview", params)
        }

        fn add_plugin_marketplace(
            &self,
            params: &ZCodeAgentAddPluginMarketplaceParams,
        ) -> Result<ZCodePluginsMarketplaceMutationResult, SharedError> {
            changing!(self, "addPluginMarketplace", params)
        }

        fn remove_plugin_marketplace(
            &self,
            params: &ZCodeAgentRemovePluginMarketplaceParams,
        ) -> Result<ZCodePluginsMarketplaceMutationResult, SharedError> {
            changing!(self, "removePluginMarketplace", params)
        }

        fn update_plugin_marketplace(
            &self,
            params: &ZCodeAgentUpdatePluginMarketplaceParams,
        ) -> Result<ZCodePluginsMarketplaceMutationResult, SharedError> {
            changing!(self, "updatePluginMarketplace", params)
        }

        fn install_plugin(
            &self,
            params: &ZCodeAgentInstallPluginParams,
        ) -> Result<ZCodePluginsInstallResult, SharedError> {
            let error = changing!(self, "installPlugin", params);
            if self.fails { error } else { Ok(installed()) }
        }

        fn cancel_plugin_operation(
            &self,
            params: &ZCodeAgentCancelPluginOperationParams,
        ) -> Result<ZCodePluginsCancelOperationResult, SharedError> {
            let error = reading!(self, "cancelPluginOperation", params);
            if self.fails { error } else { Ok(cancelled()) }
        }

        fn uninstall_plugin(
            &self,
            params: &ZCodeAgentUninstallPluginParams,
        ) -> Result<ZCodePluginsUninstallResult, SharedError> {
            changing!(self, "uninstallPlugin", params)
        }

        fn update_plugin(
            &self,
            params: &ZCodeAgentUpdatePluginParams,
        ) -> Result<ZCodePluginsInstallResult, SharedError> {
            changing!(self, "updatePlugin", params)
        }

        fn restore_builtin_plugin(
            &self,
            params: &ZCodeAgentRestoreBuiltinPluginParams,
        ) -> Result<ZCodePluginsRestoreBuiltinResult, SharedError> {
            changing!(self, "restoreBuiltinPlugin", params)
        }

        fn configure_plugin(
            &self,
            params: &ZCodeAgentConfigurePluginParams,
        ) -> Result<ZCodePluginsConfigureResult, SharedError> {
            changing!(self, "configurePlugin", params)
        }

        fn reset_plugin_config(
            &self,
            params: &ZCodeAgentResetPluginConfigParams,
        ) -> Result<ZCodePluginsConfigureResult, SharedError> {
            changing!(self, "resetPluginConfig", params)
        }

        fn validate_plugin(
            &self,
            params: &ZCodeAgentValidatePluginParams,
        ) -> Result<ZCodePluginsValidateResult, SharedError> {
            reading!(self, "validatePlugin", params)
        }

        fn describe_plugin(
            &self,
            params: &ZCodeAgentDescribePluginParams,
        ) -> Result<ZCodePluginsDescribeResult, SharedError> {
            reading!(self, "describePlugin", params)
        }

        fn set_plugin_enabled(
            &self,
            params: &ZCodeAgentSetPluginEnabledParams,
        ) -> Result<ZCodePluginsSetEnabledResult, SharedError> {
            changing!(self, "setPluginEnabled", params)
        }
    }

    fn telemetry(value: &Value) -> Option<ZCodeAgentPluginMutationTelemetry> {
        value.as_object()?;
        Some(ZCodeAgentPluginMutationTelemetry {
            entry: value["entry"].as_str().map(|text| match text {
                "store_list" => ZCodeAgentPluginMutationEntry::StoreList,
                other => panic!("an entry of no row: {other}"),
            }),
            client_kind: value["clientKind"].as_str().map(|text| match text {
                "mobile" => ZCodeAgentPluginMutationClientKind::Mobile,
                other => panic!("a client kind of no row: {other}"),
            }),
            trigger: value["trigger"].as_str().map(|text| match text {
                "sync" => ZCodeAgentPluginMutationTrigger::Sync,
                "user" => ZCodeAgentPluginMutationTrigger::User,
                other => panic!("a trigger of no row: {other}"),
            }),
        })
    }

    /// The error of a call, and the comparison with what it was given less the description.
    type Asked = (Option<SharedError>, SameAsGiven);

    fn ask(
        service: &dyn IPluginManagementService,
        method: &str,
        own: Option<ZCodeAgentPluginMutationTelemetry>,
    ) -> Asked {
        let workspace = ZCodeAgentWorkspaceTarget {
            workspace_path: "/work".to_owned(),
            ..Default::default()
        };
        let target = ZCodeAgentPluginMutationTarget {
            workspace: workspace.clone(),
            telemetry: own,
        };
        let text = |text: &str| text.to_owned();
        macro_rules! read {
            ($call:ident, $params:expr) => {{
                let params = $params;
                (service.$call(&params).err(), same_as(params))
            }};
        }
        macro_rules! change {
            ($call:ident, $params:ident { $($field:ident: $value:expr),* $(,)? }) => {
                change!($call, $params { target, $($field: $value,)* ..Default::default() })
            };
            ($call:ident, $params:expr) => {{
                let params = $params;
                let error = service.$call(&params).err();
                let mut rest = params;
                rest.target.telemetry = None;
                (error, same_as(rest))
            }};
        }
        let view = ZCodeAgentPluginViewParams {
            workspace: workspace.clone(),
            config_scope: None,
        };
        match method {
            "listPlugins" => read!(list_plugins, view),
            "getPluginsOverview" => read!(get_plugins_overview, view),
            "getPluginReferenceCatalog" => read!(
                get_plugin_reference_catalog,
                ZCodeAgentPluginReferenceCatalogParams {
                    workspace,
                    session_id: Some(text("session")),
                }
            ),
            "resolveSuggestedPluginReference" => read!(
                resolve_suggested_plugin_reference,
                ZCodeAgentResolveSuggestedPluginReferenceParams {
                    workspace,
                    stable_id: text("stable"),
                    operation_id: text("operation"),
                    client_mode: V4ClientMode::DesktopContinuous,
                    delivery_kind: ZCodeDeliveryKind::DesktopContinuous,
                }
            ),
            "cancelPluginOperation" => read!(
                cancel_plugin_operation,
                ZCodeAgentCancelPluginOperationParams {
                    operation_id: text("operation"),
                }
            ),
            "validatePlugin" => read!(
                validate_plugin,
                ZCodeAgentValidatePluginParams {
                    workspace,
                    source: Some(text("source")),
                    ..Default::default()
                }
            ),
            "describePlugin" => read!(
                describe_plugin,
                ZCodeAgentDescribePluginParams {
                    workspace,
                    marketplace: text("m"),
                    plugin_name: text("p"),
                }
            ),
            "addPluginMarketplace" => change!(
                add_plugin_marketplace,
                ZCodeAgentAddPluginMarketplaceParams { source: text("s") }
            ),
            "removePluginMarketplace" => change!(
                remove_plugin_marketplace,
                ZCodeAgentRemovePluginMarketplaceParams {
                    target,
                    marketplace: text("m"),
                }
            ),
            "updatePluginMarketplace" => change!(
                update_plugin_marketplace,
                ZCodeAgentUpdatePluginMarketplaceParams {
                    marketplace: Some(text("m"))
                }
            ),
            "installPlugin" => change!(
                install_plugin,
                ZCodeAgentInstallPluginParams {
                    plugin_name: text("p")
                }
            ),
            "uninstallPlugin" => change!(
                uninstall_plugin,
                ZCodeAgentUninstallPluginParams {
                    remove_cache: Some(true)
                }
            ),
            "updatePlugin" => change!(
                update_plugin,
                ZCodeAgentUpdatePluginParams {
                    plugin_id: Some(text("id"))
                }
            ),
            "restoreBuiltinPlugin" => change!(
                restore_builtin_plugin,
                ZCodeAgentRestoreBuiltinPluginParams {
                    target,
                    plugin_id: text("id"),
                }
            ),
            "configurePlugin" => change!(
                configure_plugin,
                ZCodeAgentConfigurePluginParams {
                    options: Map::from_iter([(text("option"), Value::Null)]),
                    plugin_id: text("id")
                }
            ),
            "resetPluginConfig" => change!(
                reset_plugin_config,
                ZCodeAgentResetPluginConfigParams {
                    plugin_id: text("id")
                }
            ),
            "setPluginEnabled" => change!(
                set_plugin_enabled,
                ZCodeAgentSetPluginEnabledParams { enabled: true }
            ),
            other => panic!("a method of no row: {other}"),
        }
    }

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    #[test]
    fn the_inner_service_is_handed_what_every_row_says() {
        let rows = rows("plugin");
        assert_eq!(rows.len(), 36);
        for row in &rows {
            let method = row["method"].as_str().expect("a method");
            let expected_error = row["outcome"]
                .as_str()
                .and_then(|text| text.strip_prefix("error "));
            let inner = Inner::new(expected_error.is_some());
            let wrapped_with = telemetry(&row["wrapped_with"]).expect("a description");
            let mut service = with_plugin_telemetry(inner.clone(), wrapped_with);
            if row["twice"] == true {
                let outer = ZCodeAgentPluginMutationTelemetry {
                    entry: Some(ZCodeAgentPluginMutationEntry::StoreList),
                    client_kind: None,
                    trigger: Some(ZCodeAgentPluginMutationTrigger::User),
                };
                service = with_plugin_telemetry(service, outer);
            }
            let (error, same_as_given) = ask(&*service, method, telemetry(&row["own"]));
            let calls = inner.calls.lock().expect("the calls").clone();
            assert_eq!(calls.len(), 1, "{method}");
            assert_eq!(calls[0].method, method);
            assert_eq!(
                calls[0].telemetry,
                telemetry(&row["handed_telemetry"]),
                "{method}"
            );
            assert_eq!(row["rest_same"], true);
            assert!(same_as_given(&*calls[0].rest), "{method}: the rest");
            if let Some(text) = expected_error {
                assert_eq!(error, Some(SharedError::message(text)), "{method}");
            }
        }
    }

    #[test]
    fn the_answer_is_the_inner_services_own() {
        let service = with_plugin_telemetry(Inner::new(false), Default::default());
        let install = service.install_plugin(&ZCodeAgentInstallPluginParams::default());
        assert_eq!(install, Ok(installed()));
        let cancel = service.cancel_plugin_operation(&Default::default());
        assert_eq!(cancel, Ok(cancelled()));
    }

    #[test]
    fn the_progress_event_is_the_inner_services_own() {
        let row = &rows("plugin-event")[0];
        assert_eq!(row["outcome"], "own-answer");
        let operation = row["handed"][0].as_str().expect("the operation");
        let inner = Inner::new(false);
        let service = with_plugin_telemetry(inner.clone(), Default::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let handle = service
            .on_dynamic_plugin_operation_progress(operation)
            .listen({
                let seen = seen.clone();
                move |progress| seen.lock().expect("the list").push(progress.clone())
            });
        let call = inner.calls.lock().expect("the calls")[0].clone();
        assert_eq!(call.method, row["method"]);
        assert!(same_as(operation.to_owned())(&*call.rest));
        let progress = ZCodePluginOperationProgressNotification {
            operation_id: operation.to_owned(),
            state: ZCodePluginOperationProgressState::Refreshing,
        };
        inner.progress.fire(&progress);
        handle.dispose();
        inner.progress.fire(&progress);
        assert_eq!(*seen.lock().expect("the list"), [progress]);
    }

    #[test]
    fn the_descriptor_names_the_channel_of_the_row() {
        let row = &rows("descriptor")[0];
        assert_eq!(row["name"], "IPluginManagementService");
        assert_eq!(
            I_PLUGIN_MANAGEMENT_SERVICE.channel_name,
            row["channel_name"]
        );
    }
}
