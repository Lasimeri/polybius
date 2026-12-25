//! Port of `packages/zcode-cua/broker-server.js` (197 lines) with the types of its
//! `broker-server.d.ts` (266): the host side of Computer Use. The original's open source carries no
//! helper: nothing here installs, starts or asks anything, and what would act answers that Computer
//! Use is not available in this build. [`CuaHelperLifecycleManager`] alone has a behaviour.
//!
//! Differences:
//! - A promise is a call that blocks and answers a result. Its error is [`CallError`], so that the
//!   error of a caller's own function passes unchanged. The calls of the traits that can wait take
//!   a cancel token, which the original has not.
//! - The resolver takes the configs of the servers as JSON objects where the original is generic: a
//!   trait object cannot be.
//! - Where the original answers less than its type declares, the member is optional: the path of
//!   [`publish_cua_broker_refresh_marker`] and every member of [`CuaPermissionStatusQueryReport`].
//! - A method a host may lack answers `None` when it does:
//!   `restart_after_current_start_preserving_transport` and `wait_for_transport`.
//!
//! No Debug: every type that holds an environment, a handle of a helper (its plugin authority is a
//! credential), the config of an MCP server or free members.
//!
//! Proven by the rows `constant`, `server`, `verifier`, `own-installer`, `host-member`, `host`,
//! `resolver` and `lifecycle` of lanes/t26/cua_helper_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_rt::CancelToken;

use crate::broker::{
    CallError, CuaGrantOwner, CuaHelperError, CuaPermissionState, HelperHealth, present,
};
pub use crate::broker::{CuaPermissionRestartOptions, CuaPermissionRestartResult};
use crate::broker_helper_constants::HELPER_APP_NAME;

pub const HELPER_ADDON_ENV: &str = "ZCODE_CUA_HELPER_ADDON";
pub const WINDOWS_DEV_CONTROL_PROTOCOL: &str = "zcode-cua-windows-dev/v1";

const UNAVAILABLE: &str = "Computer Use is not available in this build.";

/// The environment of a process.
pub type ProcessEnv = BTreeMap<String, String>;

fn unavailable_reject<T>() -> Result<T, CallError> {
    Err(CuaHelperError::unavailable().into())
}

pub type HelperLaunchSpec = Map<String, Value>;

pub fn build_helper_open_args(_spec: &HelperLaunchSpec, _launcher_pid: Option<u32>) -> Vec<String> {
    Vec::new()
}

/// The application whose permissions the system asks the user for.
pub struct HelperPermissionSubjectIdentity {
    pub app_path: String,
    pub executable_path: String,
    pub display_name: String,
    pub bundle_id: String,
    pub extra: Map<String, Value>,
}

pub fn resolve_helper_permission_subject_identity(
    _app_path: &str,
) -> Result<HelperPermissionSubjectIdentity, CuaHelperError> {
    Err(CuaHelperError::unavailable())
}

pub fn is_cua_local_development_runtime(
    _env: Option<&ProcessEnv>,
    _compiled_local_development_runtime: Option<bool>,
) -> bool {
    false
}

/// Reads the architectures of an executable.
pub type ReadExecutableArchs = Arc<dyn Fn(&str) -> Result<Vec<String>, CallError> + Send + Sync>;
/// Looks at a file and fails when it is not what it should be.
pub type VerifyFile = Arc<dyn Fn(&str) -> Result<(), CallError> + Send + Sync>;

#[derive(Clone)]
pub struct CuaHelperVerifierDependencies {
    pub read_executable_archs: ReadExecutableArchs,
    pub verify_code_signature: VerifyFile,
    pub verify_team_identifier: VerifyFile,
}

/// `Partial<CuaHelperVerifierDependencies>`.
#[derive(Clone, Default)]
pub struct PartialCuaHelperVerifierDependencies {
    pub read_executable_archs: Option<ReadExecutableArchs>,
    pub verify_code_signature: Option<VerifyFile>,
    pub verify_team_identifier: Option<VerifyFile>,
}

pub trait BrokerLogger: Send + Sync {
    fn debug(&self, trace_id: Option<&str>, args: &[Value]);
    fn info(&self, trace_id: Option<&str>, args: &[Value]);
    fn warn(&self, trace_id: Option<&str>, args: &[Value]);
    fn error(&self, trace_id: Option<&str>, args: &[Value]);
}

#[derive(Clone, Default)]
pub struct CuaHelperInstallerOptions {
    pub env: Option<ProcessEnv>,
    pub logger: Option<Arc<dyn BrokerLogger>>,
    pub bundled_app_path: Option<String>,
    pub plan: Option<Value>,
    pub dependencies: Option<PartialCuaHelperVerifierDependencies>,
}

pub trait CuaHelperInstaller: Send + Sync {
    /// The path of the installed application.
    fn ensure_installed(&self, cancel: &CancelToken) -> Result<String, CallError>;

    fn verify_installed(
        &self,
        app_path: &str,
        options: Option<&Value>,
        cancel: &CancelToken,
    ) -> Result<(), CallError>;
}

struct UnavailableInstaller;

impl CuaHelperInstaller for UnavailableInstaller {
    fn ensure_installed(&self, _cancel: &CancelToken) -> Result<String, CallError> {
        unavailable_reject()
    }

    fn verify_installed(
        &self,
        _app_path: &str,
        _options: Option<&Value>,
        _cancel: &CancelToken,
    ) -> Result<(), CallError> {
        unavailable_reject()
    }
}

pub fn create_cua_helper_installer(
    _options: CuaHelperInstallerOptions,
) -> Arc<dyn CuaHelperInstaller> {
    Arc::new(UnavailableInstaller)
}

pub fn default_cua_helper_verifier_dependencies() -> CuaHelperVerifierDependencies {
    CuaHelperVerifierDependencies {
        read_executable_archs: Arc::new(|_| unavailable_reject()),
        verify_code_signature: Arc::new(|_| unavailable_reject()),
        verify_team_identifier: Arc::new(|_| unavailable_reject()),
    }
}

pub fn cua_broker_refresh_marker_path(_socket_path: &str) -> Option<String> {
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuaBrokerRefreshMarkerHandle {
    pub path: Option<String>,
}

#[derive(Clone, Copy, Default)]
pub struct PublishCuaBrokerRefreshMarkerOptions<'a> {
    pub deadline_ms: Option<u64>,
    pub now: Option<&'a (dyn Fn() -> u64 + Sync)>,
}

pub fn publish_cua_broker_refresh_marker(
    _socket_path: &str,
    _options: PublishCuaBrokerRefreshMarkerOptions<'_>,
) -> CuaBrokerRefreshMarkerHandle {
    CuaBrokerRefreshMarkerHandle { path: None }
}

pub type HelperNativeAddon = Map<String, Value>;

pub fn load_real_native_addon(
    _options: Option<&Value>,
) -> Result<HelperNativeAddon, CuaHelperError> {
    Err(CuaHelperError::unavailable())
}

pub fn resolve_packaged_native_addon_path(_options: Option<&Value>) -> Option<String> {
    None
}

pub fn resolve_in_tree_addon_path(_options: Option<&Value>) -> Option<String> {
    None
}

pub type AxReadOnlySource = Map<String, Value>;

pub fn create_ax_read_only_methods(
    _source: &AxReadOnlySource,
    _registry: Option<&Value>,
    _options: Option<&Value>,
) -> Map<String, Value> {
    Map::new()
}

pub const ROLE_TO_KIND: &[(&str, &str)] = &[];

pub fn role_to_kind(_role: &str) -> Option<&'static str> {
    None
}

/// Takes the helper that is given up; `None` when there never was one.
pub type DisposeManaged<Managed> =
    Box<dyn Fn(Option<Managed>) -> Result<(), CallError> + Send + Sync>;

pub struct CuaHelperAcquireOptions<'a, Managed> {
    /// Asked first; a refusal makes nothing and leaves the current one.
    pub is_admitted: Option<&'a dyn Fn() -> bool>,
    /// Declared by the original's type and never asked.
    pub should_retain_current: Option<&'a dyn Fn(&Managed) -> bool>,
    pub create: &'a dyn Fn() -> Result<Option<Managed>, CallError>,
}

struct Lifecycle<Managed> {
    current: Option<Managed>,
    disposed: bool,
}

/// Holds the helper that was made last.
pub struct CuaHelperLifecycleManager<Managed> {
    dispose: Option<DisposeManaged<Managed>>,
    state: Mutex<Lifecycle<Managed>>,
}

impl<Managed: Clone> CuaHelperLifecycleManager<Managed> {
    pub fn new(dispose: Option<DisposeManaged<Managed>>) -> Self {
        Self {
            dispose,
            state: Mutex::new(Lifecycle {
                current: None,
                disposed: false,
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, Lifecycle<Managed>> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Makes a helper and keeps it in the place of the current one, also when none was made. The
    /// one before is not disposed.
    pub fn acquire(
        &self,
        options: &CuaHelperAcquireOptions<'_, Managed>,
    ) -> Result<Option<Managed>, CallError> {
        if options.is_admitted.is_some_and(|admitted| !admitted()) {
            return Ok(None);
        }
        let managed = (options.create)()?;
        self.state().current.clone_from(&managed);
        Ok(managed)
    }

    pub fn peek(&self) -> Option<Managed> {
        self.state().current.clone()
    }

    pub fn disposed(&self) -> bool {
        self.state().disposed
    }

    /// Hands the given helper, or else the current one, to the dispose function. The current one
    /// stays where it is, and a later call hands it over again.
    pub fn dispose(&self, managed: Option<Managed>) -> Result<(), CallError> {
        self.state().disposed = true;
        match &self.dispose {
            Some(dispose) => dispose(managed.or_else(|| self.peek())),
            None => Ok(()),
        }
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct CuaProductMcpServerResolverContext {
    pub workspace_path: Option<String>,
    pub workspace_identity: Option<String>,
    pub extra: Map<String, Value>,
}

#[derive(Clone, PartialEq)]
pub struct CuaHelperTransportHandle {
    pub socket_path: String,
    pub plugin_authority: String,
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuaProbeReport {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<String>,
}

/// What the helper reports of its permissions.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CuaPermissionStatusQueryReport {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub grant_owner: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub owner: Option<Option<CuaGrantOwner>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessibility: Option<CuaPermissionState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessibility_probe: Option<CuaProbeReport>,
    /// Never stale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_recording: Option<CuaPermissionState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_capture_probe: Option<CuaProbeReport>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, PartialEq)]
pub struct CuaHelperHandle {
    pub socket_path: String,
    pub launch_socket_path: Option<String>,
    pub plugin_authority: String,
    pub helper_app_path: Option<String>,
    pub bundle_id: Option<String>,
    pub pid: Option<u32>,
    pub extra: Map<String, Value>,
}

#[derive(Default)]
pub struct CuaHelperTransportRestartOptions<'a> {
    /// Called before a helper is started anew.
    pub before_fresh_start: Option<&'a (dyn Fn() + Sync)>,
    pub extra: Map<String, Value>,
}

pub struct CuaHelperTransportRestartResult {
    pub handle: CuaHelperHandle,
    pub reused: bool,
}

pub trait CuaProductHelperHost: Send + Sync {
    fn running(&self) -> bool;
    fn socket_path(&self) -> Option<String>;
    fn plugin_authority(&self) -> Option<String>;
    fn start(&self, cancel: &CancelToken) -> Result<CuaHelperHandle, CallError>;
    fn stop(&self, cancel: &CancelToken) -> Result<(), CallError>;
    fn restart(&self, cancel: &CancelToken) -> Result<CuaHelperHandle, CallError>;
    fn restart_after_current_start(
        &self,
        cancel: &CancelToken,
    ) -> Result<CuaHelperHandle, CallError>;

    /// `None` for a host that has no such method.
    fn restart_after_current_start_preserving_transport(
        &self,
        _options: Option<&CuaHelperTransportRestartOptions<'_>>,
        _cancel: &CancelToken,
    ) -> Option<Result<CuaHelperTransportRestartResult, CallError>> {
        None
    }

    /// `None` for a host that has no such method; a [`CuaHelperHost`] has it.
    fn wait_for_transport(
        &self,
        _timeout_ms: Option<u64>,
        _cancel: &CancelToken,
    ) -> Option<Result<CuaHelperTransportHandle, CallError>> {
        None
    }

    fn check_health(
        &self,
        timeout_ms: Option<u64>,
        cancel: &CancelToken,
    ) -> Result<HelperHealth, CallError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuaScreenCaptureProbeResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub trait CuaHelperHost: CuaProductHelperHost {
    fn reserved_transport(&self) -> Option<CuaHelperTransportHandle>;
    fn query_screen_capture_probe(
        &self,
        cancel: &CancelToken,
    ) -> Result<CuaScreenCaptureProbeResult, CallError>;
    /// Never stale.
    fn query_screen_recording_preflight(
        &self,
        cancel: &CancelToken,
    ) -> Result<Option<CuaPermissionState>, CallError>;
    fn query_permission_status(
        &self,
        cancel: &CancelToken,
    ) -> Result<CuaPermissionStatusQueryReport, CallError>;
}

/// Would hold the workspaces a helper is enabled for; it keeps nothing.
#[derive(Debug, Default)]
pub struct CuaProductHelperWorkspaceRegistry;

impl CuaProductHelperWorkspaceRegistry {
    pub fn set_enabled(
        &self,
        _context: Option<&CuaProductMcpServerResolverContext>,
        _enabled: bool,
    ) {
    }
}

#[derive(Clone, Default)]
pub struct CreateProductCuaHelperHostOptions {
    pub logger: Option<Arc<dyn BrokerLogger>>,
    pub env: Option<ProcessEnv>,
    pub helper_installer: Option<Arc<dyn CuaHelperInstaller>>,
    pub bundled_helper_app_path: Option<String>,
    pub health_timeout_ms: Option<u64>,
    pub extra: Map<String, Value>,
}

struct UnavailableHost;

impl CuaProductHelperHost for UnavailableHost {
    fn running(&self) -> bool {
        false
    }

    fn socket_path(&self) -> Option<String> {
        None
    }

    fn plugin_authority(&self) -> Option<String> {
        None
    }

    fn start(&self, _cancel: &CancelToken) -> Result<CuaHelperHandle, CallError> {
        unavailable_reject()
    }

    fn stop(&self, _cancel: &CancelToken) -> Result<(), CallError> {
        Ok(())
    }

    fn restart(&self, _cancel: &CancelToken) -> Result<CuaHelperHandle, CallError> {
        unavailable_reject()
    }

    fn restart_after_current_start(
        &self,
        _cancel: &CancelToken,
    ) -> Result<CuaHelperHandle, CallError> {
        unavailable_reject()
    }

    fn wait_for_transport(
        &self,
        _timeout_ms: Option<u64>,
        _cancel: &CancelToken,
    ) -> Option<Result<CuaHelperTransportHandle, CallError>> {
        Some(unavailable_reject())
    }

    fn check_health(
        &self,
        _timeout_ms: Option<u64>,
        _cancel: &CancelToken,
    ) -> Result<HelperHealth, CallError> {
        unavailable_reject()
    }
}

impl CuaHelperHost for UnavailableHost {
    fn reserved_transport(&self) -> Option<CuaHelperTransportHandle> {
        None
    }

    fn query_screen_capture_probe(
        &self,
        _cancel: &CancelToken,
    ) -> Result<CuaScreenCaptureProbeResult, CallError> {
        Ok(CuaScreenCaptureProbeResult {
            ok: false,
            reason: Some(UNAVAILABLE.to_owned()),
        })
    }

    fn query_screen_recording_preflight(
        &self,
        _cancel: &CancelToken,
    ) -> Result<Option<CuaPermissionState>, CallError> {
        Ok(None)
    }

    fn query_permission_status(
        &self,
        _cancel: &CancelToken,
    ) -> Result<CuaPermissionStatusQueryReport, CallError> {
        Ok(CuaPermissionStatusQueryReport::default())
    }
}

pub fn create_product_cua_helper_host(
    _options: CreateProductCuaHelperHostOptions,
) -> Arc<dyn CuaHelperHost> {
    Arc::new(UnavailableHost)
}

#[derive(Default)]
pub struct IsOfficialCuaPluginEnabledForWorkspaceOptions {
    pub env: Option<ProcessEnv>,
    pub working_directory: Option<String>,
    pub extra: Map<String, Value>,
}

pub fn is_official_cua_plugin_enabled_for_workspace(
    _options: Option<&IsOfficialCuaPluginEnabledForWorkspaceOptions>,
) -> bool {
    false
}

pub type CuaProductMcpServerConfigLike = Map<String, Value>;

pub trait CuaProductMcpServerResolver: Send + Sync {
    fn resolve_mcp_servers(
        &self,
        servers: Option<Vec<CuaProductMcpServerConfigLike>>,
        context: Option<&CuaProductMcpServerResolverContext>,
        cancel: &CancelToken,
    ) -> Result<Option<Vec<CuaProductMcpServerConfigLike>>, CallError>;

    fn restart(&self, cancel: &CancelToken) -> Result<(), CallError>;

    fn restart_after_permission_grant(
        &self,
        onboarding_session_id: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<(), CallError>;
}

struct UnavailableResolver;

impl CuaProductMcpServerResolver for UnavailableResolver {
    fn resolve_mcp_servers(
        &self,
        servers: Option<Vec<CuaProductMcpServerConfigLike>>,
        _context: Option<&CuaProductMcpServerResolverContext>,
        _cancel: &CancelToken,
    ) -> Result<Option<Vec<CuaProductMcpServerConfigLike>>, CallError> {
        Ok(servers)
    }

    fn restart(&self, _cancel: &CancelToken) -> Result<(), CallError> {
        Err(UNAVAILABLE.into())
    }

    fn restart_after_permission_grant(
        &self,
        _onboarding_session_id: Option<&str>,
        _cancel: &CancelToken,
    ) -> Result<(), CallError> {
        Err(UNAVAILABLE.into())
    }
}

/// Whether a turn is running that a restart would disturb.
pub type HasActiveTurn = Arc<dyn Fn() -> bool + Send + Sync>;

pub fn create_cua_product_mcp_server_resolver(
    _host: Arc<dyn CuaProductHelperHost>,
    _has_active_turn: Option<HasActiveTurn>,
) -> Arc<dyn CuaProductMcpServerResolver> {
    Arc::new(UnavailableResolver)
}

/// Waits for the startup itself; the deadline is not looked at, as in the original.
pub fn wait_for_cua_helper_startup<T>(startup: impl FnOnce() -> T, _deadline_ms: Option<u64>) -> T {
    startup()
}

pub fn is_potential_zcode_cua_agent_mcp_server(_server: &Value) -> bool {
    false
}

pub fn is_screen_capture_probe_success(_probe: Option<&CuaScreenCaptureProbeResult>) -> bool {
    false
}

pub fn mark_cua_product_helper_agent_env_unavailable(_host: &dyn CuaProductHelperHost) {}

pub fn has_cua_product_helper_agent_env_unavailable(_host: &dyn CuaProductHelperHost) -> bool {
    false
}

pub fn clear_cua_product_helper_agent_env_unavailable(_host: &dyn CuaProductHelperHost) {}

pub fn reap_orphaned_helpers(_logger: Option<&dyn BrokerLogger>, _env: Option<&ProcessEnv>) {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelperPermissionRequestResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn unavailable_request() -> HelperPermissionRequestResult {
    HelperPermissionRequestResult {
        ok: false,
        reason: Some(UNAVAILABLE.to_owned()),
    }
}

pub fn request_helper_accessibility_permission_via_launch_services(
    _options: Option<&Value>,
) -> HelperPermissionRequestResult {
    unavailable_request()
}

pub fn request_helper_screen_recording_permission_via_launch_services(
    _options: Option<&Value>,
) -> HelperPermissionRequestResult {
    unavailable_request()
}

pub fn resolve_helper_app_name(_env: Option<&ProcessEnv>) -> &'static str {
    HELPER_APP_NAME
}

pub fn resolve_cua_helper_install_root(_env: &ProcessEnv) -> Option<String> {
    None
}

pub fn standalone_helper_candidate_paths(_env: Option<&ProcessEnv>) -> Vec<String> {
    Vec::new()
}

/// No server is added: the list comes back as it is.
pub fn inject_permission_broker_agent_mcp_servers<T>(
    servers: Option<Vec<T>>,
    _options: &Value,
) -> Option<Vec<T>> {
    servers
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/cua_helper_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    fn json_of(value: impl Serialize) -> Option<Value> {
        Some(serde_json::to_value(value).expect("an answer is JSON"))
    }

    fn error_of(error: &CallError) -> Value {
        let message = error.to_string();
        match error.downcast_ref::<CuaHelperError>() {
            Some(it) => json!({ "name": "CuaHelperError", "message": message, "code": it.code }),
            None => json!({ "name": "Error", "message": message }),
        }
    }

    /// Compares an answer, `None` for undefined, or an error with a row; prints neither.
    fn same(row: &Value, outcome: Result<Option<Value>, CallError>, case: &str) {
        let (answer, error) = match outcome {
            Ok(answer) => (answer, None),
            Err(it) => (None, Some(error_of(&it))),
        };
        assert!(
            answer.as_ref() == row.get("answer"),
            "{case}: another answer"
        );
        assert!(error.as_ref() == row.get("error"), "{case}: another error");
    }

    fn configs(value: &Value) -> Option<Vec<Map<String, Value>>> {
        serde_json::from_value(value.clone()).expect("a list of configs")
    }

    #[test]
    fn every_function_answers_as_in_the_original() {
        let (env, cancel) = (ProcessEnv::new(), CancelToken::new());
        let host = create_product_cua_helper_host(CreateProductCuaHelperHostOptions::default());
        for row in rows("server", 26) {
            let name = row["name"].as_str().expect("a name");
            let outcome: Result<Option<Value>, CallError> = match name {
                "buildHelperOpenArgs" => Ok(json_of(build_helper_open_args(&Map::new(), Some(7)))),
                "resolveHelperPermissionSubjectIdentity" => {
                    resolve_helper_permission_subject_identity("/a")
                        .map(|_| None)
                        .map_err(CallError::from)
                }
                "isCuaLocalDevelopmentRuntime" => Ok(json_of(is_cua_local_development_runtime(
                    Some(&env),
                    Some(true),
                ))),
                "cuaBrokerRefreshMarkerPath" => {
                    Ok(cua_broker_refresh_marker_path("/s").map(Value::from))
                }
                "publishCuaBrokerRefreshMarker" => {
                    let options = PublishCuaBrokerRefreshMarkerOptions::default();
                    let handle = publish_cua_broker_refresh_marker("/s", options);
                    let path = handle.path.map(|it| ("path".to_owned(), it.into()));
                    Ok(Some(Value::Object(Map::from_iter(path))))
                }
                "loadRealNativeAddon" => load_real_native_addon(None)
                    .map(|_| None)
                    .map_err(CallError::from),
                "resolvePackagedNativeAddonPath" => {
                    Ok(resolve_packaged_native_addon_path(None).map(Value::from))
                }
                "resolveInTreeAddonPath" => Ok(resolve_in_tree_addon_path(None).map(Value::from)),
                "createAxReadOnlyMethods" => Ok(json_of(create_ax_read_only_methods(
                    &Map::new(),
                    None,
                    None,
                ))),
                "ROLE_TO_KIND" => {
                    let kinds = ROLE_TO_KIND.iter();
                    let kinds = kinds.map(|(role, kind)| ((*role).to_owned(), json!(kind)));
                    Ok(Some(Value::Object(kinds.collect())))
                }
                "roleToKind" => Ok(role_to_kind("button").map(Value::from)),
                "isOfficialCuaPluginEnabledForWorkspace" => {
                    Ok(json_of(is_official_cua_plugin_enabled_for_workspace(None)))
                }
                "waitForCuaHelperStartup" => {
                    let startup = || row["args"][0].clone();
                    Ok(Some(wait_for_cua_helper_startup(startup, Some(5))))
                }
                "isPotentialZCodeCuaAgentMcpServer" => Ok(json_of(
                    is_potential_zcode_cua_agent_mcp_server(&row["args"][0]),
                )),
                "isScreenCaptureProbeSuccess" => {
                    let probe = CuaScreenCaptureProbeResult {
                        ok: true,
                        reason: None,
                    };
                    Ok(json_of(is_screen_capture_probe_success(Some(&probe))))
                }
                "markCuaProductHelperAgentEnvUnavailable" => {
                    mark_cua_product_helper_agent_env_unavailable(&*host);
                    Ok(None)
                }
                "hasCuaProductHelperAgentEnvUnavailable" => Ok(json_of(
                    has_cua_product_helper_agent_env_unavailable(&*host),
                )),
                "clearCuaProductHelperAgentEnvUnavailable" => {
                    clear_cua_product_helper_agent_env_unavailable(&*host);
                    Ok(None)
                }
                "reapOrphanedHelpers" => {
                    reap_orphaned_helpers(None, Some(&env));
                    Ok(None)
                }
                "requestHelperAccessibilityPermissionViaLaunchServices" => Ok(json_of(
                    request_helper_accessibility_permission_via_launch_services(None),
                )),
                "requestHelperScreenRecordingPermissionViaLaunchServices" => Ok(json_of(
                    request_helper_screen_recording_permission_via_launch_services(None),
                )),
                "resolveHelperAppName" => Ok(json_of(resolve_helper_app_name(Some(&env)))),
                "resolveCuaHelperInstallRoot" => Ok(json_of(resolve_cua_helper_install_root(&env))),
                "standaloneHelperCandidatePaths" => {
                    Ok(json_of(standalone_helper_candidate_paths(Some(&env))))
                }
                "injectPermissionBrokerAgentMcpServers" => {
                    let servers = configs(&row["args"][0]);
                    let servers = inject_permission_broker_agent_mcp_servers(servers, &json!({}));
                    Ok(servers.and_then(json_of))
                }
                _ => panic!("{name}: no such function"),
            };
            same(&row, outcome, name);
        }
        let verifier = default_cua_helper_verifier_dependencies();
        for row in rows("verifier", 3) {
            let name = row["name"].as_str().expect("a name");
            let outcome = match name {
                "readExecutableArchs" => (verifier.read_executable_archs)("/a").map(json_of),
                "verifyCodeSignature" => (verifier.verify_code_signature)("/a").map(|()| None),
                _ => (verifier.verify_team_identifier)("/a").map(|()| None),
            };
            same(&row, outcome, name);
        }
        let installer = create_cua_helper_installer(CuaHelperInstallerOptions::default());
        for row in rows("own-installer", 2) {
            let name = row["name"].as_str().expect("a name");
            let outcome = match name {
                "ensureInstalled" => installer.ensure_installed(&cancel).map(json_of),
                _ => installer
                    .verify_installed("/a", None, &cancel)
                    .map(|()| None),
            };
            same(&row, outcome, name);
        }
        for row in rows("constant", 9) {
            match row["name"].as_str() {
                Some("HELPER_ADDON_ENV") => assert_eq!(row["value"], HELPER_ADDON_ENV),
                Some("WINDOWS_DEV_CONTROL_PROTOCOL") => {
                    assert_eq!(row["value"], WINDOWS_DEV_CONTROL_PROTOCOL);
                }
                _ => {}
            }
        }
    }

    #[test]
    fn the_host_has_no_helper() {
        let cancel = CancelToken::new();
        let host = create_product_cua_helper_host(CreateProductCuaHelperHostOptions::default());
        for row in rows("host-member", 5) {
            let name = row["name"].as_str().expect("a name");
            let answer = match name {
                "running" => json_of(host.running()),
                "socketPath" => json_of(host.socket_path()),
                "pluginAuthority" => json_of(host.plugin_authority()),
                "reservedTransport" => host.reserved_transport().map(|_| Value::Null),
                _ => host
                    .restart_after_current_start_preserving_transport(None, &cancel)
                    .map(|_| Value::Null),
            };
            same(&row, Ok(answer), name);
        }
        for row in rows("host", 9) {
            let name = row["name"].as_str().expect("a name");
            let outcome = match name {
                "start" => host.start(&cancel).map(|_| None),
                "stop" => host.stop(&cancel).map(|()| None),
                "restart" => host.restart(&cancel).map(|_| None),
                "restartAfterCurrentStart" => {
                    host.restart_after_current_start(&cancel).map(|_| None)
                }
                "waitForTransport" => host
                    .wait_for_transport(None, &cancel)
                    .expect("the host has the method")
                    .map(|_| None),
                "checkHealth" => host.check_health(None, &cancel).map(json_of),
                "queryScreenCaptureProbe" => host.query_screen_capture_probe(&cancel).map(json_of),
                "queryScreenRecordingPreflight" => host
                    .query_screen_recording_preflight(&cancel)
                    .map(|state| state.and_then(json_of)),
                "queryPermissionStatus" => host.query_permission_status(&cancel).map(json_of),
                _ => panic!("{name}: no such method"),
            };
            same(&row, outcome, name);
        }
    }

    #[test]
    fn the_resolver_changes_no_server() {
        let cancel = CancelToken::new();
        let host = create_product_cua_helper_host(CreateProductCuaHelperHostOptions::default());
        let resolver = create_cua_product_mcp_server_resolver(host, None);
        for row in rows("resolver", 4) {
            let name = row["name"].as_str().expect("a name");
            let outcome = match name {
                "resolveMcpServers" => resolver
                    .resolve_mcp_servers(configs(&row["args"][0]), None, &cancel)
                    .map(|servers| servers.and_then(json_of)),
                "restart" => resolver.restart(&cancel).map(|()| None),
                _ => resolver
                    .restart_after_permission_grant(Some("id"), &cancel)
                    .map(|()| None),
            };
            same(&row, outcome, name);
        }
    }

    #[test]
    fn the_lifecycle_hands_over_what_the_original_does() {
        for (at, row) in rows("lifecycle", 7).iter().enumerate() {
            let calls: Arc<Mutex<Vec<Value>>> = Arc::default();
            let (seen, fails) = (calls.clone(), row["disposer"] == "fails");
            let taken = move |managed: Option<String>| {
                seen.lock().expect("the calls").push(json!(managed));
                if fails {
                    return Err("the disposer failed".into());
                }
                Ok(())
            };
            let dispose: Option<DisposeManaged<String>> =
                (row["disposer"] != "absent").then(|| Box::new(taken) as _);
            let manager = CuaHelperLifecycleManager::new(dispose);
            let steps = row["steps"].as_array().expect("steps");
            for (step, line) in steps.iter().zip(row["lines"].as_array().expect("lines")) {
                calls.lock().expect("the calls").clear();
                let created = Mutex::new(0);
                let outcome = if step["op"] == "dispose" {
                    let managed = step["managed"].as_str().map(str::to_owned);
                    manager.dispose(managed).map(|()| None)
                } else {
                    let admitted = step["admitted"].as_bool();
                    let is_admitted = || admitted == Some(true);
                    let create = || {
                        *created.lock().expect("the count") += 1;
                        Ok(step["create"].as_str().map(str::to_owned))
                    };
                    let answer = manager.acquire(&CuaHelperAcquireOptions {
                        is_admitted: admitted.is_some().then_some(&is_admitted),
                        should_retain_current: None,
                        create: &create,
                    });
                    answer.map(|managed| managed.map(Value::from))
                };
                let case = format!("row {at}");
                same(line, outcome, &case);
                assert_eq!(line["created"], *created.lock().expect("the count"));
                assert_eq!(line["calls"], json!(*calls.lock().expect("the calls")));
                assert_eq!(line.get("peek"), manager.peek().map(Value::from).as_ref());
                assert_eq!(line["disposed"], manager.disposed(), "{case}");
            }
        }
    }
}
