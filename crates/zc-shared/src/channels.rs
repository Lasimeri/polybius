//! Port of `packages/shared/src/channels.ts`: the communication channel names and the
//! request / response map of the platform channels (kept in one place so cross-process channel
//! strings do not scatter).
//!
//! Each `as const` name object is a `wire_string_enum!` enum with the same name, keys as
//! variants and values as literals (`VALUES` / `ALL` in declaration order); the derived
//! `typeof X[keyof typeof X]` name types are aliases of those enums. The enum bodies were
//! generated from the TypeScript and are pinned by `lanes/q1/pin_channels.ts` (302 rows,
//! SHA-256 over object / key / value). Per-entry comments are carried where the TypeScript
//! wrote them in English (and translated for the small channel objects); the Chinese one-line
//! descriptions of the large objects are not carried.
//!
//! `PlatformChannelMap` is a TypeScript type-level map (channel to request / response type,
//! erased at run time). Its port is [`PLATFORM_CHANNEL_MAP`]: one row per entry, in order, with
//! the request and response types as the TypeScript type text (whitespace collapsed, line
//! comments dropped), generated from the source.

use serde::{Deserialize, Serialize};

crate::wire_string_enum! {
    /// RPC service channel names, carried by ChannelServer / ChannelClient; they match
    /// `ServiceDescriptor.channelName`.
    pub enum ServiceChannels {
        File = "file",
        MediaPreview = "media-preview",
        System = "system",
        Terminal = "terminal",
        Git = "git",
        GitCheckpoint = "git-checkpoint",
        Setting = "setting",
        Credential = "credential",
        CuaPermission = "cua-permission",
        /// producer-owned PiP session presentation client
        CuaPipSession = "cua-pip-session",
        Broadcast = "broadcast",
        ZCodeTask = "zcode-task",
        WindowController = "window-controller",
        ZCodeAgent = "zcode-agent",
        ZCodeSession = "zcode-session",
        ConversationShare = "conversation-share",
        FileWatcher = "file-watcher",
        OAuth = "oauth",
        OrcaRouter = "orcarouter",
        ProviderSettings = "provider-settings",
        ModelSelection = "model-selection",
        ProviderProvisioningTarget = "provider-provisioning-target",
        UsageStats = "usage-stats",
        CodingPlanSubscription = "coding-plan-subscription",
        ClientConfig = "client-config",
        ClientScenes = "client-scenes",
        CloudContent = "cloud-content",
        MarketingTouch = "marketing-touch",
        Skills = "skills",
        SkillSync = "skill-sync",
        McpSync = "mcp-sync",
        PluginSync = "plugin-sync",
        Plugins = "plugins",
        PluginManagement = "plugin-management",
        PluginUiBridge = "plugin-ui-bridge",
        PluginUiSampling = "plugin-ui-sampling",
        PluginUiAppTools = "plugin-ui-app-tools",
        Subagents = "subagents",
        Commands = "commands",
        Hooks = "hooks",
        Memory = "memory",
        OutputStyle = "output-style",
        SettingsSync = "settings-sync",
        Bots = "bots",
        AstrBotBridge = "bots-astrbot-bridge",
        Feedback = "feedback",
        PromptAttachmentTransfer = "prompt-attachment-transfer",
        OffPeakTask = "off-peak-task",
        HighspeedCard = "highspeed-card",
        OnboardingRecord = "onboarding-record",
        Project = "project",
        TaskGroups = "task-groups",
        RemoteProjects = "remote-projects",
        WindowProject = "window-project",
        WindowRemoteProjects = "window-remote-projects",
        WindowProjectChanges = "window-project-changes",
        SourceServerWorkspace = "source-server-workspace",
        SourceServerManagement = "source-server-management",
    }
}

/// `ServiceChannelName`.
pub type ServiceChannelName = ServiceChannels;

crate::wire_string_enum! {
    /// Electron IPC channel names for operations only the desktop main process can handle; used
    /// only between preload and main.
    pub enum PlatformChannels {
        PluginSandboxDispose = "zcode:plugin-sandbox-dispose",
        PluginSandboxCopyImage = "zcode:plugin-sandbox-copy-image",
        PluginSandboxConsumeUserGesture = "zcode:plugin-sandbox-consume-user-gesture",
        PluginSandboxOwnerWebContentsId = "zcode:plugin-sandbox-owner-web-contents-id",
        SelectDirectory = "zcode:select-directory",
        SelectFile = "zcode:select-file",
        SelectFiles = "zcode:select-files",
        OpenDataRootImport = "zcode:open-data-root-import",
        CreateTempTextAttachment = "zcode:create-temp-text-attachment",
        MaterializeWorkflowArtifactFile = "zcode:materialize-workflow-artifact-file",
        SaveFile = "zcode:save-file",
        PrintToPdf = "zcode:print-to-pdf",
        RemoteConnectionLog = "zcode:remote-connection-log",
        RemoteSessionClosed = "zcode:remote-session-closed",
        BotRemoteWorkspaceReconnected = "zcode:bot-remote-workspace-reconnected",
        ActivateOrSetWorkspace = "zcode:activate-or-set-workspace",
        ConnectRemote = "zcode:connect-remote",
        CancelPendingRemoteConnection = "zcode:cancel-pending-remote-connection",
        BindRemoteWorkspaceSessionContext = "zcode:bind-remote-workspace-session-context",
        StartWebRemoteControl = "zcode:start-web-remote-control",
        ResetWebRemoteControlPairing = "zcode:reset-web-remote-control-pairing",
        StopWebRemoteControl = "zcode:stop-web-remote-control",
        GetWebRemoteControlStatus = "zcode:get-web-remote-control-status",
        WebRemoteControlStatusChanged = "zcode:web-remote-control-status-changed",
        DisposeRemoteSession = "zcode:dispose-remote-session",
        IsDockerAvailable = "zcode:is-docker-available",
        ListWSLDistros = "zcode:list-wsl-distros",
        ListDockerContainers = "zcode:list-docker-containers",
        ListSSHConfigAliases = "zcode:list-ssh-config-aliases",
        LoadMcpFromUserDirectory = "zcode:load-mcp-from-user-directory",
        SaveMcpToUserDirectory = "zcode:save-mcp-to-user-directory",
        GetCloseToTrayCapability = "zcode:get-close-to-tray-capability",
        Log = "zcode:log",
        SyncWindowTabs = "zcode:sync-window-tabs",
        SyncWebRemoteControlWorkspaces = "zcode:sync-web-remote-control-workspaces",
        SyncWebRemoteControlTasks = "zcode:sync-web-remote-control-tasks",
        WebRemoteControlReconnectWorkspace = "zcode:web-remote-control-reconnect-workspace",
        SyncWindowUnreadCount = "zcode:sync-window-unread-count",
        SyncActiveTaskSession = "zcode:sync-active-task-session",
        SyncAppSettings = "zcode:sync-app-settings",
        SetShortcutRecordingActive = "zcode:set-shortcut-recording-active",
        FocusTab = "zcode:focus-tab",
        NewTab = "zcode:new-tab",
        CloseActiveContextRequest = "zcode:close-active-context-request",
        OpenBrowserUrl = "zcode:open-browser-url",
        EmbeddedBrowserPermissionPrompt = "zcode:embedded-browser-permission-prompt",
        EmbeddedBrowserPermissionResolve = "zcode:embedded-browser-permission-resolve",
        BrowserViewReady = "zcode:browser-view-ready",
        BrowserViewOperation = "zcode:browser-view-operation",
        BrowserViewVisibility = "zcode:browser-view-visibility",
        BrowserViewViewportChanged = "zcode:browser-view-viewport-changed",
        BrowserViewScreenshotSurfacePrepare = "zcode:browser-view-screenshot-surface-prepare",
        BrowserViewScreenshotSurfaceReady = "zcode:browser-view-screenshot-surface-ready",
        BrowserViewScreenshotSurfaceRelease = "zcode:browser-view-screenshot-surface-release",
        BrowserViewCloseTab = "zcode:browser-view-close-tab",
        BrowserViewSuspend = "zcode:browser-view-suspend",
        BrowserViewRestore = "zcode:browser-view-restore",
        NewTask = "zcode:new-task",
        OpenWorkspace = "zcode:open-workspace",
        OpenWorkspacePath = "zcode:open-workspace-path",
        OpenFeedbackDialog = "zcode:open-feedback-dialog",
        OpenTicketsPanel = "zcode:open-tickets-panel",
        WindowFullscreenChanged = "zcode:window-fullscreen-changed",
        GetDesktopWindowChromeState = "zcode:get-desktop-window-chrome-state",
        DesktopWindowChromeStateChanged = "zcode:desktop-window-chrome-state-changed",
        WindowControlsOverlayChanged = "zcode:window-controls-overlay-changed",
        WindowControlsOverlayReady = "zcode:window-controls-overlay-ready",
        GetResourceUsageSnapshot = "zcode:get-resource-usage-snapshot",
        SetResourceUsageSamplingActive = "zcode:set-resource-usage-sampling-active",
        GetNetworkCaptureSnapshot = "zcode:get-network-capture-snapshot",
        ClearNetworkCapture = "zcode:clear-network-capture",
        OpenResourceManager = "zcode:open-resource-manager",
        StorageStartScan = "zcode:storage-start-scan",
        StorageCancelScan = "zcode:storage-cancel-scan",
        StorageGetSnapshot = "zcode:storage-get-snapshot",
        StorageClean = "zcode:storage-clean",
        StorageRevealPath = "zcode:storage-reveal-path",
        StorageScanProgress = "zcode:storage-scan-progress",
        OpenExternal = "zcode:open-external",
        CanOpenCommunity = "zcode:can-open-community",
        OpenInFileManager = "zcode:open-in-file-manager",
        OpenExternalFile = "zcode:open-external-file",
        OpenCuaPermissionOnboarding = "zcode:open-cua-permission-onboarding",
        CancelCuaPermissionOnboarding = "zcode:cancel-cua-permission-onboarding",
        PrepareCuaHelperPermissionDrag = "zcode:prepare-cua-helper-permission-drag",
        StartCuaHelperPermissionDrag = "zcode:start-cua-helper-permission-drag",
        NotifyCuaHelperPermissionDragEnded = "zcode:notify-cua-helper-permission-drag-ended",
        OAuthRegisterState = "zcode:oauth-register-state",
        OAuthCallback = "zcode:oauth-callback",
        PaymentCallback = "zcode:payment-callback",
        ShareImport = "zcode:share-import",
        OAuthCallbackHandled = "zcode:oauth-callback-handled",
        RendererReady = "zcode:renderer-ready",
        ShowTaskNotification = "zcode:show-task-notification",
        TaskNotificationSound = "zcode:task-notification-sound",
        TaskNotificationClick = "zcode:task-notification-click",
        ExportLogs = "zcode:export-logs",
        CaptureWindowScreenshot = "zcode:capture-window-screenshot",
        BrowserViewAttachGuest = "zcode:browser-view-attach-guest",
        BrowserViewLoadUrl = "zcode:browser-view-load-url",
        BrowserViewDetachGuest = "zcode:browser-view-detach-guest",
        BrowserViewCloseTabFromRenderer = "zcode:browser-view-close-tab-from-renderer",
        BrowserViewReportResidency = "zcode:browser-view-report-residency",
        BrowserViewSuspendReady = "zcode:browser-view-suspend-ready",
        BrowserViewEnsureResident = "zcode:browser-view-ensure-resident",
        BrowserViewRestoreTabs = "zcode:browser-view-restore-tabs",
        BrowserViewUpdateViewport = "zcode:browser-view-update-viewport",
        EmbeddedBrowserJavaScriptDialog = "zcode:embedded-browser-javascript-dialog",
        ImportChromeBrowserData = "zcode:import-chrome-browser-data",
        ClearEmbeddedBrowserData = "zcode:clear-embedded-browser-data",
        GetEmbeddedBrowserSitePermissions = "zcode:get-embedded-browser-site-permissions",
        SetEmbeddedBrowserSitePermission = "zcode:set-embedded-browser-site-permission",
        ClearEmbeddedBrowserSitePermissions = "zcode:clear-embedded-browser-site-permissions",
        ResetEmbeddedBrowserSitePermission = "zcode:reset-embedded-browser-site-permission",
        UpdateReady = "zcode:update-ready",
        UpdateCheckResult = "zcode:update-check-result",
        UpdateStateChanged = "zcode:update-state-changed",
        GetUpdateState = "zcode:get-update-state",
        DownloadUpdate = "zcode:download-update",
        CancelUpdateDownload = "zcode:cancel-update-download",
        OpenUpdateStatusWindow = "zcode:open-update-status-window",
        GetAutoUpdatePreferences = "zcode:get-auto-update-preferences",
        SetAutoDownloadAndInstallUpdates = "zcode:set-auto-download-and-install-updates",
        GetDesktopSessionActivity = "zcode:get-desktop-session-activity",
        GetDesktopZoomLevel = "zcode:get-desktop-zoom-level",
        DesktopZoomLevelChanged = "zcode:desktop-zoom-level-changed",
        GetZCodeStdioTapDevState = "zcode:get-zcode-stdio-tap-dev-state",
        SettingsChanged = "zcode:settings-changed",
        ApplicationLocaleChanged = "zcode:application-locale-changed",
        GetSystemLocale = "zcode:get-system-locale",
        PostUpdateReleaseNotes = "zcode:post-update-release-notes",
        AcknowledgePostUpdateReleaseNotes = "zcode:ack-post-update-release-notes",
        SkipUpdateVersion = "zcode:skip-update-version",
        QuitAndInstallUpdate = "zcode:quit-and-install-update",
        GetInstalledEditors = "zcode:get-installed-editors",
        GetApplicationIcon = "zcode:get-application-icon",
        OpenInEditor = "zcode:open-in-editor",
        ExecuteDesktopCommand = "zcode:execute-desktop-command",
        SetApplicationLocale = "zcode:set-application-locale",
        SetTitleBarTheme = "zcode:set-title-bar-theme",
        MigrateLegacyCommonMcp = "zcode:migrate-legacy-common-mcp",
        GetDeviceId = "zcode:get-device-id",
        PluginSandboxExecutionActive = "zcode:plugin-sandbox-execution-active",
        SelectDirectories = "zcode:select-directories",
        RemoteSessionReconnected = "zcode:remote-session-reconnected",
        RequestSourceSettingsAttachment = "zcode:request-source-settings-attachment",
        WebRemoteControlAuthStateChanged = "zcode:web-remote-control-auth-state-changed",
    }
}

/// `PlatformChannelName`.
pub type PlatformChannelName = PlatformChannels;

crate::wire_string_enum! {
    /// The `sendToHost` / `ipc-message` channels of the Electron `<webview>` (the fixed guest
    /// preload to the embedder renderer); they do not go through the main process.
    pub enum EmbeddedBrowserWebviewChannels {
        /// When the guest cannot keep consuming scrolling in a direction, it hands the 2D delta
        /// to the free-size canvas.
        WheelBoundary = "zcode:embedded-browser-wheel-boundary",
    }
}

/// The payload of [`EmbeddedBrowserWebviewChannels::WheelBoundary`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedBrowserWheelBoundaryPayload {
    /// The horizontal delta.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub delta_x: f64,
    /// The vertical delta.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub delta_y: f64,
}

crate::wire_string_enum! {
    /// The `sendToHost` / `ipc-message` channels of the Electron `<webview>`
    /// (partition=persist:zcode-coding-plan). The website calls them through the
    /// window.zcodeBridge the preload injects, not through the main process.
    pub enum CodingPlanWebviewChannels {
        /// After a successful purchase the website tells the app to refresh entitlements and
        /// close the webview.
        PurchaseComplete = "zcode:coding-plan-purchase-complete",
    }
}

crate::wire_string_enum! {
    /// The main to guest preload channels of the plugin UI sandbox guest
    /// (partition=plugin-sandbox:<id>). The preload only hands the MessagePort group to the
    /// trusted shell through window.postMessage and exposes no contextBridge API.
    pub enum PluginSandboxChannels {
        /// main to guest: `{ sandboxId, initId, names }` plus port1[]; the shell builds the host
        /// ports from it.
        Init = "zcode:plugin-sandbox-init",
    }
}

/// The provider of a coding plan purchase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodingPlanPurchaseProvider {
    /// `"zai"`
    Zai,
    /// `"bigmodel"`
    Bigmodel,
}

/// The purchase complete payload. provider has the shape of the website's CodingPlanProvider /
/// the auth-ready event's detail.provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodingPlanPurchaseCompletePayload {
    /// The provider.
    pub provider: CodingPlanPurchaseProvider,
    /// The client timestamp, for app-side dedupe and logs; not part of equality judgments.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub timestamp: f64,
}

/// The values of the website's `window.__zcodeLang__`, the same as the app IntlProvider's
/// locale. When the app locale changes, executeJavaScript rewrites the variable and dispatches
/// the lang-change event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CodingPlanWebviewLocale {
    /// `"zh-CN"`
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// `"en-US"`
    #[serde(rename = "en-US")]
    EnUs,
}

/// The detail of the website's lang-change event. The app dispatches the
/// `zcode-coding-plan-lang-change` CustomEvent in the main world through executeJavaScript; the
/// website (zcodeBridge.onLangChange or a direct window.addEventListener) switches its copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodingPlanWebviewLangChangeDetail {
    /// The locale.
    pub locale: CodingPlanWebviewLocale,
}

crate::wire_string_enum! {
    /// Internal transport channels, for framework-level communication such as MessagePort
    /// forwarding.
    pub enum InternalChannels {
        DatabaseStartupState = "zcode:database-startup-state",
        DatabaseStartupControl = "zcode:database-startup-control",
        /// main to renderer: forwards a MessagePort (through webContents.postMessage).
        ServicePort = "zcode:service-port",
        /// main to renderer: forwards the window host's scoped MessagePort.
        ScopedServicePort = "zcode:scoped-service-port",
        /// renderer to main: the scoped MessagePort is registered, the attachment can switch
        /// safely.
        ScopedServicePortReady = "zcode:scoped-service-port-ready",
        /// preload to renderer: the main process confirmed the system notification was shown,
        /// the renderer may play the sound.
        TaskNotificationSound = "zcode:task-notification-sound",
        /// main to the host renderer: the plugin UI sandbox's MessagePort group (port2[]),
        /// payload `{ sandboxId, initId, names }`.
        PluginSandboxPorts = "zcode:plugin-sandbox-ports",
        SourceSettingsServicePort = "zcode:source-settings-service-port",
    }
}

/// Deprecated: `/ws` ignores this header; the constant stays only for old clients.
#[deprecated(note = "`/ws` ignores this header; kept only for old clients")]
pub const ZCODE_RPC_CLIENT_MODE_HEADER: &str = "x-zcode-rpc-client-mode";
/// Desktop first requests it through a protected HTTP endpoint, then consumes it once in the
/// `/ws/host` handshake.
pub const ZCODE_RPC_HOST_CAPABILITY_HEADER: &str = "x-zcode-rpc-host-capability";

crate::wire_string_enum! {
    /// Initialization message types from main to the host process (postMessage between main and
    /// host).
    pub enum HostMessageTypes {
        DatabaseStartupControl = "database-startup-control",
        InitLocal = "init-local",
        ConnectRemoteWorkspace = "connect-remote-workspace",
        CancelRemoteWorkspaceConnect = "cancel-remote-workspace-connect",
        BindRemoteWorkspaceContext = "bind-remote-workspace-context",
        DisposeRemoteWorkspaceSession = "dispose-remote-workspace-session",
        AttachServicePort = "attach-service-port",
        DetachServicePort = "detach-service-port",
        Dispose = "dispose",
        Broadcast = "broadcast",
        BroadcastClaimResult = "broadcast-claim-result",
        TaskRealtimeDeliver = "task-realtime-deliver",
        TaskRunLeaseResult = "task-run-lease-result",
        TaskOwnerCommandDeliver = "task-owner-command-deliver",
        TaskOwnerCommandResult = "task-owner-command-result",
        BotRemoteWorkspaceReconnectResult = "bot-remote-workspace-reconnect-result",
        BotRemoteWorkspaceConnectionStatusResult = "bot-remote-workspace-connection-status-result",
        BotRemoteWorkspaceRuntimePort = "bot-remote-workspace-runtime-port",
        SessionMessageDeliver = "session-message-deliver",
        SessionMessageDeliveryResult = "session-message-delivery-result",
        FeedbackLogArchiveResult = "feedback-log-archive-result",
        CronRun = "cron-run",
        OffPeakRun = "off-peak-run",
        BrowserExecuteResult = "browser-execute-result",
        LocalMediaPreviewPathAuthorizeResult = "local-media-preview-path-authorize-result",
        PluginSandboxRegisterResult = "plugin-sandbox-register-result",
        CuaPipFocusChanged = "cua-pip-focus-changed",
        ProviderProvisioningExecute = "provider-provisioning-execute",
        ResourceUsageSnapshotRequest = "resource-usage-snapshot-request",
        ResourceUsageSnapshotCancel = "resource-usage-snapshot-cancel",
        NetworkCapture = "network-capture",
        PrepareProjectWorkspace = "prepare-project-workspace",
        CancelRemoteWorkspaceBind = "cancel-remote-workspace-bind",
        ApplicationLocaleChanged = "application-locale-changed",
    }
}

crate::wire_string_enum! {
    /// Feedback message types from the host process to main.
    pub enum HostResponseTypes {
        DatabaseStartupState = "database-startup-state",
        RemoteWorkspaceConnectionLog = "remote-workspace-connection-log",
        RemoteWorkspaceConnected = "remote-workspace-connected",
        RemoteWorkspaceConnectFailed = "remote-workspace-connect-failed",
        RemoteWorkspaceClosed = "remote-workspace-closed",
        Log = "log",
        AgentProcessSpawned = "agent-process-spawned",
        AgentProcessReady = "agent-process-ready",
        AgentProcessExited = "agent-process-exited",
        AgentProcessError = "agent-process-error",
        AgentProcessException = "agent-process-exception",
        AgentResourceSample = "agent-resource-sample",
        HostResourceSample = "host-resource-sample",
        McpResourceSamples = "mcp-resource-samples",
        ToolExecResource = "tool-exec-resource",
        ResourceUsageSnapshotResult = "resource-usage-snapshot-result",
        NetworkCaptureBatch = "network-capture-batch",
        AgentRunningTaskCountChanged = "agent-running-task-count-changed",
        WorkspaceRunningTaskCountChanged = "workspace-running-task-count-changed",
        CuaOperationState = "cua-operation-state",
        RemoteWorkspaceAcquired = "remote-workspace-acquired",
        Broadcast = "broadcast",
        BroadcastClaimRequest = "broadcast-claim-request",
        BroadcastClaimCommit = "broadcast-claim-commit",
        BroadcastClaimRelease = "broadcast-claim-release",
        TaskRealtimePublish = "task-realtime-publish",
        TaskStreamOpPublish = "task-stream-op-publish",
        TaskRunLeaseAcquire = "task-run-lease-acquire",
        TaskRunLeaseRelease = "task-run-lease-release",
        TaskOwnerCommandRequest = "task-owner-command-request",
        TaskOwnerCommandResult = "task-owner-command-result",
        BotRemoteWorkspaceReconnectRequest = "bot-remote-workspace-reconnect-request",
        BotRemoteWorkspaceConnectionStatusRequest = "bot-remote-workspace-connection-status-request",
        BotRemoteWorkspaceRuntimePortRequest = "bot-remote-workspace-runtime-port-request",
        SessionMessageSendRequested = "session-message-send-requested",
        SessionRouteAnnounce = "session-route-announce",
        SessionMessageDeliverResult = "session-message-deliver-result",
        FeedbackLogArchiveRequest = "feedback-log-archive-request",
        CronRunResult = "cron-run-result",
        OffPeakRunResult = "off-peak-run-result",
        CronSchedulerWakeRequest = "cron-scheduler-wake-request",
        OffPeakSchedulerWakeRequest = "off-peak-scheduler-wake-request",
        BrowserExecuteRequest = "browser-execute-request",
        LocalMediaPreviewPathAuthorizeRequest = "local-media-preview-path-authorize-request",
        PluginSandboxRegisterRequest = "plugin-sandbox-register-request",
        NetworkTelemetryBatch = "network-telemetry-batch",
        ProviderProvisioningSourceChanged = "provider-provisioning-source-changed",
        ProviderProvisioningExecutionResult = "provider-provisioning-execution-result",
        ProjectWorkspacePrepared = "project-workspace-prepared",
        RemoteWorkspaceContextBound = "remote-workspace-context-bound",
        RemoteWorkspaceContextBindFailed = "remote-workspace-context-bind-failed",
        RemoteWorkspaceReconnected = "remote-workspace-reconnected",
    }
}

/// One entry of `PlatformChannelMap`: the channel, the TypeScript request type and the
/// TypeScript response type.
pub type PlatformChannelSignature = (PlatformChannels, &'static str, &'static str);

/// `PlatformChannelMap`: the request / response types of the platform channels, in declaration
/// order (122 entries; channels absent here are fire-and-forget or event-only in the
/// TypeScript too).
pub const PLATFORM_CHANNEL_MAP: &[PlatformChannelSignature] = &[
    (PlatformChannels::SelectDirectory, "void", "string | null"),
    (PlatformChannels::SelectFile, "void", "string | null"),
    (PlatformChannels::SelectFiles, "void", "string[]"),
    (PlatformChannels::OpenDataRootImport, "void", "void"),
    (
        PlatformChannels::CreateTempTextAttachment,
        "CreateTempTextAttachmentRequest",
        "CreateTempTextAttachmentResult",
    ),
    (
        PlatformChannels::MaterializeWorkflowArtifactFile,
        "MaterializeWorkflowArtifactFileRequest",
        "MaterializeWorkflowArtifactFileResult",
    ),
    (
        PlatformChannels::SaveFile,
        "SaveFileRequest",
        "SaveFileResult",
    ),
    (PlatformChannels::PrintToPdf, "void", "PrintPageToPdfResult"),
    (
        PlatformChannels::RemoteConnectionLog,
        "{ label: string; requestId?: string; sessionId?: string; level: \"info\" | \"warn\" | \"error\"; source: string; message: string; timestamp: string; }",
        "void",
    ),
    (
        PlatformChannels::RemoteSessionClosed,
        "RemoteSessionClosedEvent",
        "void",
    ),
    (
        PlatformChannels::BotRemoteWorkspaceReconnected,
        "BotRemoteWorkspaceReconnectedEvent",
        "void",
    ),
    (
        PlatformChannels::ActivateOrSetWorkspace,
        "string",
        "{ activated: boolean }",
    ),
    (PlatformChannels::OpenWorkspacePath, "string", "void"),
    (
        PlatformChannels::ConnectRemote,
        "ConnectRemoteRequest",
        "{ success: boolean; error?: string; sessionId?: string }",
    ),
    (
        PlatformChannels::CancelPendingRemoteConnection,
        "CancelPendingRemoteConnectionRequest",
        "void",
    ),
    (
        PlatformChannels::BindRemoteWorkspaceSessionContext,
        "BindRemoteWorkspaceSessionContextRequest",
        "void",
    ),
    (
        PlatformChannels::StartWebRemoteControl,
        "WebRemoteControlContext",
        "WebRemoteControlStartOperationResult",
    ),
    (
        PlatformChannels::ResetWebRemoteControlPairing,
        "WebRemoteControlContext",
        "WebRemoteControlStartOperationResult",
    ),
    (PlatformChannels::StopWebRemoteControl, "void", "void"),
    (
        PlatformChannels::GetWebRemoteControlStatus,
        "void",
        "WebRemoteControlStatus",
    ),
    (
        PlatformChannels::WebRemoteControlStatusChanged,
        "WebRemoteControlStatus",
        "void",
    ),
    (PlatformChannels::DisposeRemoteSession, "string", "void"),
    (PlatformChannels::IsDockerAvailable, "void", "boolean"),
    (PlatformChannels::ListWSLDistros, "void", "WSLDistro[]"),
    (
        PlatformChannels::ListDockerContainers,
        "void",
        "DockerContainerInfo[]",
    ),
    (
        PlatformChannels::ListSSHConfigAliases,
        "void",
        "SSHConfigAliasOption[]",
    ),
    (
        PlatformChannels::LoadMcpFromUserDirectory,
        "LoadCliMcpFromUserDirectoryRequest",
        "LoadCliMcpFromUserDirectoryResult",
    ),
    (
        PlatformChannels::SaveMcpToUserDirectory,
        "SaveCliMcpToUserDirectoryRequest",
        "{ success: boolean; error?: string }",
    ),
    (
        PlatformChannels::MigrateLegacyCommonMcp,
        "MigrateLegacyCommonMcpRequest",
        "MigrateLegacyCommonMcpResult",
    ),
    (
        PlatformChannels::Log,
        "{ level: \"info\" | \"warn\" | \"error\"; args: unknown[] }",
        "void",
    ),
    (
        PlatformChannels::SyncWebRemoteControlWorkspaces,
        "WebRemoteControlWorkspaceTarget[]",
        "void",
    ),
    (
        PlatformChannels::SyncWebRemoteControlTasks,
        "WebRemoteControlTaskTarget[]",
        "void",
    ),
    (
        PlatformChannels::WebRemoteControlReconnectWorkspace,
        "WebRemoteControlReconnectWorkspaceRequest",
        "WebRemoteControlReconnectWorkspaceResult",
    ),
    (PlatformChannels::SyncWindowUnreadCount, "number", "void"),
    (
        PlatformChannels::SyncAppSettings,
        "Partial<AppSettings>",
        "void",
    ),
    (
        PlatformChannels::GetResourceUsageSnapshot,
        "void",
        "ResourceUsageSnapshot",
    ),
    (
        PlatformChannels::SetResourceUsageSamplingActive,
        "boolean",
        "void",
    ),
    (
        PlatformChannels::StorageStartScan,
        "void",
        "{ jobId: string }",
    ),
    (PlatformChannels::StorageCancelScan, "string", "void"),
    (
        PlatformChannels::StorageGetSnapshot,
        "void",
        "StorageUsageSnapshot | null",
    ),
    (
        PlatformChannels::StorageClean,
        "StorageCleanRequest",
        "StorageCleanResult",
    ),
    (PlatformChannels::StorageRevealPath, "string", "void"),
    (PlatformChannels::OpenExternal, "string", "void"),
    (
        PlatformChannels::OpenBrowserUrl,
        "EmbeddedBrowserOpenUrlRequest",
        "void",
    ),
    (
        PlatformChannels::EmbeddedBrowserPermissionPrompt,
        "EmbeddedBrowserPermissionPromptEvent",
        "void",
    ),
    (
        PlatformChannels::EmbeddedBrowserPermissionResolve,
        "EmbeddedBrowserPermissionResolveRequest",
        "void",
    ),
    (
        PlatformChannels::GetEmbeddedBrowserSitePermissions,
        "void",
        "EmbeddedBrowserSitePermissionsSnapshot",
    ),
    (
        PlatformChannels::SetEmbeddedBrowserSitePermission,
        "EmbeddedBrowserSitePermissionUpdateRequest",
        "EmbeddedBrowserSitePermissionsSnapshot",
    ),
    (
        PlatformChannels::ClearEmbeddedBrowserSitePermissions,
        "void",
        "EmbeddedBrowserSitePermissionsSnapshot",
    ),
    (
        PlatformChannels::ResetEmbeddedBrowserSitePermission,
        "EmbeddedBrowserSitePermissionResetRequest",
        "EmbeddedBrowserSitePermissionsSnapshot",
    ),
    (
        PlatformChannels::BrowserViewReady,
        "{ workspaceKey: string; remoteSessionId?: string; sessionId: string; tabId: string; browserId: string; browserGeneration: number; }",
        "void",
    ),
    (
        PlatformChannels::BrowserViewVisibility,
        "{ visible: boolean; workspaceKey: string; remoteSessionId: string | undefined; sessionId: string; tabId?: string; browserId: string; browserGeneration: number; }",
        "void",
    ),
    (
        PlatformChannels::BrowserViewViewportChanged,
        "BrowserViewViewportChangedPayload",
        "void",
    ),
    (
        PlatformChannels::BrowserViewScreenshotSurfacePrepare,
        "BrowserViewScreenshotSurfacePreparePayload",
        "void",
    ),
    (
        PlatformChannels::BrowserViewScreenshotSurfaceReady,
        "BrowserViewScreenshotSurfaceReadyPayload",
        "void",
    ),
    (
        PlatformChannels::BrowserViewScreenshotSurfaceRelease,
        "BrowserViewScreenshotSurfaceReleasePayload",
        "void",
    ),
    (
        PlatformChannels::BrowserViewCloseTab,
        "BrowserViewCloseTabNotification",
        "void",
    ),
    (
        PlatformChannels::BrowserViewSuspend,
        "BrowserViewResidencyTransitionPayload",
        "void",
    ),
    (
        PlatformChannels::BrowserViewRestore,
        "BrowserViewResidencyTransitionPayload",
        "void",
    ),
    (PlatformChannels::CanOpenCommunity, "Locale", "boolean"),
    (
        PlatformChannels::OpenInFileManager,
        "string",
        "{ success: boolean; error?: string }",
    ),
    (
        PlatformChannels::OpenExternalFile,
        "string",
        "{ success: boolean; error?: string }",
    ),
    (
        PlatformChannels::OpenCuaPermissionOnboarding,
        "OpenCuaPermissionOnboardingOptions | undefined",
        "CuaAccessibilitySettingsResult",
    ),
    (
        PlatformChannels::PrepareCuaHelperPermissionDrag,
        "undefined",
        "PrepareCuaHelperPermissionDragResult",
    ),
    (
        PlatformChannels::StartCuaHelperPermissionDrag,
        "undefined",
        "void",
    ),
    (
        PlatformChannels::NotifyCuaHelperPermissionDragEnded,
        "undefined",
        "void",
    ),
    (
        PlatformChannels::CancelCuaPermissionOnboarding,
        "{ operationId: string }",
        "void",
    ),
    (
        PlatformChannels::OAuthRegisterState,
        "OAuthStateRegistration",
        "void",
    ),
    (PlatformChannels::OAuthCallback, "string", "void"),
    (PlatformChannels::PaymentCallback, "string", "void"),
    (
        PlatformChannels::ShareImport,
        "{ shareCode: string }",
        "void",
    ),
    (PlatformChannels::OAuthCallbackHandled, "void", "void"),
    (PlatformChannels::RendererReady, "void", "void"),
    (
        PlatformChannels::ShowTaskNotification,
        "TaskNotificationPayload",
        "void",
    ),
    (PlatformChannels::TaskNotificationSound, "void", "void"),
    (PlatformChannels::TaskNotificationClick, "string", "void"),
    (PlatformChannels::WindowFullscreenChanged, "boolean", "void"),
    (
        PlatformChannels::GetDesktopWindowChromeState,
        "void",
        "DesktopWindowChromeState",
    ),
    (
        PlatformChannels::DesktopWindowChromeStateChanged,
        "DesktopWindowChromeState",
        "void",
    ),
    (
        PlatformChannels::WindowControlsOverlayChanged,
        "WindowControlsOverlayMetrics",
        "void",
    ),
    (
        PlatformChannels::WindowControlsOverlayReady,
        "WindowControlsOverlayReadyPayload",
        "void",
    ),
    (
        PlatformChannels::ExportLogs,
        "void",
        "{ success: boolean; path?: string; error?: string }",
    ),
    (
        PlatformChannels::CaptureWindowScreenshot,
        "void",
        "{ dataBase64: string; filename: string; contentType: string; size: number; } | null",
    ),
    (
        PlatformChannels::BrowserViewAttachGuest,
        "{ key: string; webContentsId: number; active?: boolean; workspaceKey?: string; remoteSessionId?: string; sessionId?: string; residencyGeneration?: number; }",
        "void",
    ),
    (
        PlatformChannels::BrowserViewDetachGuest,
        "{ key: string; webContentsId: number }",
        "boolean",
    ),
    (
        PlatformChannels::BrowserViewCloseTabFromRenderer,
        "BrowserViewCloseTabRequest",
        "void",
    ),
    (
        PlatformChannels::BrowserViewReportResidency,
        "BrowserViewResidencyReportPayload",
        "void",
    ),
    (
        PlatformChannels::BrowserViewSuspendReady,
        "{ tabId: string; generation: number }",
        "void",
    ),
    (
        PlatformChannels::BrowserViewEnsureResident,
        "BrowserViewCloseTabRequest",
        "void",
    ),
    (
        PlatformChannels::BrowserViewRestoreTabs,
        "BrowserViewRestoreTabsRequest",
        "BrowserViewRestoredTabShell[]",
    ),
    (
        PlatformChannels::BrowserViewUpdateViewport,
        "{ tabId: string; viewport: BrowserViewportSize | null }",
        "void",
    ),
    (
        PlatformChannels::EmbeddedBrowserJavaScriptDialog,
        "{ type: \"alert\" | \"confirm\"; message: string; }",
        "{ handled: boolean; value?: boolean; }",
    ),
    (PlatformChannels::UpdateReady, "string", "void"),
    (
        PlatformChannels::UpdateCheckResult,
        "UpdateCheckResultPayload",
        "void",
    ),
    (
        PlatformChannels::UpdateStateChanged,
        "UpdateStatePayload",
        "void",
    ),
    (
        PlatformChannels::GetUpdateState,
        "void",
        "UpdateStatePayload",
    ),
    (PlatformChannels::DownloadUpdate, "void", "void"),
    (PlatformChannels::CancelUpdateDownload, "void", "void"),
    (PlatformChannels::OpenUpdateStatusWindow, "void", "void"),
    (
        PlatformChannels::GetAutoUpdatePreferences,
        "void",
        "{ autoDownloadAndInstallUpdates: boolean; }",
    ),
    (
        PlatformChannels::SetAutoDownloadAndInstallUpdates,
        "boolean",
        "void",
    ),
    (PlatformChannels::SettingsChanged, "void", "void"),
    (PlatformChannels::ApplicationLocaleChanged, "Locale", "void"),
    (PlatformChannels::GetSystemLocale, "void", "Locale"),
    (
        PlatformChannels::GetDesktopSessionActivity,
        "void",
        "{ runningAgentSessionCount: number; }",
    ),
    (
        PlatformChannels::GetDesktopZoomLevel,
        "void",
        "DesktopZoomState",
    ),
    (
        PlatformChannels::DesktopZoomLevelChanged,
        "DesktopZoomState",
        "void",
    ),
    (
        PlatformChannels::PostUpdateReleaseNotes,
        "PostUpdateReleaseNotesPayload",
        "void",
    ),
    (
        PlatformChannels::AcknowledgePostUpdateReleaseNotes,
        "string",
        "void",
    ),
    (PlatformChannels::SkipUpdateVersion, "string", "void"),
    (PlatformChannels::QuitAndInstallUpdate, "void", "void"),
    (
        PlatformChannels::GetInstalledEditors,
        "void",
        "EditorInfo[]",
    ),
    (
        PlatformChannels::GetApplicationIcon,
        "string | import(\"./platform.js\").ApplicationIconRequest",
        "import(\"./platform.js\").ApplicationIconInfo | null",
    ),
    (
        PlatformChannels::OpenInEditor,
        "{ editorId: string; path: string; options?: OpenInEditorOptions }",
        "{ success: boolean; error?: string }",
    ),
    (PlatformChannels::CloseActiveContextRequest, "void", "void"),
    (
        PlatformChannels::ExecuteDesktopCommand,
        "DesktopCommandId",
        "unknown",
    ),
    (PlatformChannels::SetApplicationLocale, "Locale", "void"),
    (
        PlatformChannels::SetTitleBarTheme,
        "DesktopTitleBarTheme",
        "void",
    ),
    (PlatformChannels::SelectDirectories, "void", "string[]"),
    (
        PlatformChannels::RemoteSessionReconnected,
        "RemoteSessionReconnectedEvent",
        "void",
    ),
    (
        PlatformChannels::RequestSourceSettingsAttachment,
        "{ sourceServerId: string }",
        "{ attachmentId: string }",
    ),
    (
        PlatformChannels::WebRemoteControlAuthStateChanged,
        "WebRemoteControlAuthStateChange",
        "void",
    ),
];

/// The request and response type text of a platform channel, when the map lists it.
pub fn platform_channel_signature(
    channel: PlatformChannels,
) -> Option<(&'static str, &'static str)> {
    PLATFORM_CHANNEL_MAP
        .iter()
        .find(|(entry, _, _)| *entry == channel)
        .map(|(_, request, response)| (*request, *response))
}

#[cfg(test)]
mod tests {
    use ring::digest::{Context, SHA256};

    use super::*;

    fn hash_rows<T: Copy + std::fmt::Debug>(
        context: &mut Context,
        object: &str,
        all: &[T],
        as_str: fn(T) -> &'static str,
    ) -> usize {
        for value in all {
            context.update(format!("{object}\t{value:?}\t{}\n", as_str(*value)).as_bytes());
        }
        all.len()
    }

    // Pinned by lanes/q1/pin_channels.ts.
    #[test]
    fn name_objects_match_the_typescript() {
        let mut context = Context::new(&SHA256);
        let counts = [
            hash_rows(
                &mut context,
                "ServiceChannels",
                ServiceChannels::ALL,
                ServiceChannels::as_str,
            ),
            hash_rows(
                &mut context,
                "PlatformChannels",
                PlatformChannels::ALL,
                PlatformChannels::as_str,
            ),
            hash_rows(
                &mut context,
                "EmbeddedBrowserWebviewChannels",
                EmbeddedBrowserWebviewChannels::ALL,
                EmbeddedBrowserWebviewChannels::as_str,
            ),
            hash_rows(
                &mut context,
                "CodingPlanWebviewChannels",
                CodingPlanWebviewChannels::ALL,
                CodingPlanWebviewChannels::as_str,
            ),
            hash_rows(
                &mut context,
                "PluginSandboxChannels",
                PluginSandboxChannels::ALL,
                PluginSandboxChannels::as_str,
            ),
            hash_rows(
                &mut context,
                "InternalChannels",
                InternalChannels::ALL,
                InternalChannels::as_str,
            ),
            hash_rows(
                &mut context,
                "HostMessageTypes",
                HostMessageTypes::ALL,
                HostMessageTypes::as_str,
            ),
            hash_rows(
                &mut context,
                "HostResponseTypes",
                HostResponseTypes::ALL,
                HostResponseTypes::as_str,
            ),
        ];
        assert_eq!(counts, [58, 147, 1, 1, 1, 8, 34, 52]);
        assert_eq!(
            zc_libs::codec::hex_encode(context.finish().as_ref()),
            "d59905919a51ffb535236d86a01d2e095278943369c3e9ea03093f53f97511da"
        );
        assert_eq!(
            ZCODE_RPC_HOST_CAPABILITY_HEADER,
            "x-zcode-rpc-host-capability"
        );
    }

    #[test]
    fn the_map_lists_platform_channels_once() {
        assert_eq!(PLATFORM_CHANNEL_MAP.len(), 122);
        for (index, (channel, _, _)) in PLATFORM_CHANNEL_MAP.iter().enumerate() {
            assert!(
                PLATFORM_CHANNEL_MAP[..index]
                    .iter()
                    .all(|(other, _, _)| other != channel),
                "{channel:?} twice"
            );
        }
        assert_eq!(
            platform_channel_signature(PlatformChannels::RequestSourceSettingsAttachment),
            Some(("{ sourceServerId: string }", "{ attachmentId: string }"))
        );
        assert_eq!(platform_channel_signature(PlatformChannels::NewTab), None);
        assert_eq!(
            serde_json::to_value(PlatformChannels::SelectDirectory).expect("serializes"),
            serde_json::json!("zcode:select-directory")
        );
    }
}
