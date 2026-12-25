//! Port of `packages/shared/src/test-ids.ts`: every `data-testid`, the single source shared by
//! the UI components and the E2E tests.
//!
//! New test ids are added in this file, not hard-coded as strings in components.
//!
//! Difference from the TypeScript: the per-constant UI descriptions (one Chinese doc comment per
//! id naming the element it marks) are not carried over; the section comments are kept and
//! translated, and every value is byte-identical.

// Provider authentication and sidebar profile menu
pub const TID_LOGIN_TRIGGER: &str = "login-trigger";
pub const TID_LOGIN_USE_API_KEY_BUTTON: &str = "login-use-api-key-button";
pub const TID_LOGIN_API_KEY_PROVIDER_TRIGGER: &str = "login-api-key-provider-trigger";
pub const TID_LOGIN_API_KEY_PROVIDER_ITEM: &str = "login-api-key-provider-item";
pub const TID_LOGIN_API_KEY_INPUT: &str = "login-api-key-input";
pub const TID_LOGIN_API_KEY_CONTINUE_BUTTON: &str = "login-api-key-continue-button";
pub const TID_LOGIN_API_KEY_CANCEL_BUTTON: &str = "login-api-key-cancel-button";
pub const TID_LOGIN_API_KEY_SKIP_BUTTON: &str = "login-api-key-skip-button";
pub const TID_LOGIN_API_KEY_ERROR: &str = "login-api-key-error";
pub const TID_OAUTH_LOGIN_BUTTON: &str = "oauth-login-button";
pub const TID_OAUTH_CANCEL: &str = "oauth-cancel";
pub const TID_OAUTH_ERROR: &str = "oauth-error";
// App
pub const TID_APP_HEADER: &str = "app-header";
pub const TID_LOCALE_TOGGLE: &str = "locale-toggle";
pub const TID_THEME_TOGGLE: &str = "theme-toggle";
pub const TID_LOGOUT_BUTTON: &str = "logout-button";
pub const TID_TERMINAL_TOGGLE: &str = "terminal-toggle";
pub const TID_SIDE_PANE_TOGGLE: &str = "side-pane-toggle";
// The full view of the side pane: the enter / exit button, the conversation tab, the
// conversation host and the parts of the floating window.
pub const TID_SIDE_PANE_FULL_VIEW_TOGGLE: &str = "side-pane-full-view-toggle";
pub const TID_SIDE_PANE_FULL_VIEW_CONVERSATION_TAB: &str = "side-pane-full-view-conversation-tab";
pub const TID_SIDE_PANE_FULL_VIEW_HOST: &str = "side-pane-full-view-host";
pub const TID_SIDE_PANE_FULL_VIEW_HEADER: &str = "side-pane-full-view-floating-header";
pub const TID_SIDE_PANE_FULL_VIEW_DRAWER: &str = "side-pane-full-view-floating-drawer";
pub const TID_SIDE_PANE_FULL_VIEW_EXPAND: &str = "side-pane-full-view-floating-expand";
pub const TID_SIDE_PANE_FULL_VIEW_RUNNING: &str = "side-pane-full-view-floating-running";
pub const TID_SIDE_PANE_FULL_VIEW_MINIMIZE: &str = "side-pane-full-view-floating-minimize";
pub const TID_SIDE_PANE_FULL_VIEW_HANDLE: &str = "side-pane-full-view-floating-handle";
pub const TID_SIDE_PANE_FULL_VIEW_BUBBLE: &str = "side-pane-full-view-floating-bubble";
pub const TID_SIDE_PANE_FULL_VIEW_ANSWER_BUBBLE: &str = "side-pane-full-view-answer-bubble";
pub const TID_SIDE_PANE_FULL_VIEW_ANSWER_BUBBLE_CLOSE: &str =
    "side-pane-full-view-answer-bubble-close";
pub const TID_SIDE_PANE_FULL_VIEW_MENU_OPEN_CONVERSATION: &str =
    "side-pane-full-view-menu-open-conversation";
pub const TID_SIDE_PANE_FULL_VIEW_MENU_MINIMIZE: &str = "side-pane-full-view-menu-minimize";
pub const TID_TERMINAL_CLOSE_BUTTON: &str = "terminal-close-button";
pub const TID_BROWSER_TOGGLE: &str = "browser-toggle";
pub const TID_GIT_TOGGLE: &str = "git-toggle";
pub const TID_BROWSER_PANE: &str = "browser-pane";
pub const TID_BROWSER_CLOSE_BUTTON: &str = "browser-close-button";
pub const TID_GIT_PANE: &str = "git-pane";
pub const TID_GIT_CLOSE_BUTTON: &str = "git-close-button";
pub const TID_GIT_ACTION_TRIGGER: &str = "git-action-trigger";
pub const TID_GIT_COMMIT_DIALOG: &str = "git-commit-dialog";
pub const TID_GIT_COMMIT_MESSAGE_INPUT: &str = "git-commit-message-input";
pub const TID_GIT_COMMIT_GENERATE_BUTTON: &str = "git-commit-generate-button";
pub const TID_GIT_COMMIT_INCLUDE_UNSTAGED: &str = "git-commit-include-unstaged";
pub const TID_GIT_COMMIT_ACTION_COMMAND: &str = "git-commit-action-command";
pub const TID_GIT_COMMIT_ACTION_ITEM: &str = "git-commit-action-item";
pub const TID_BROWSER_ADDRESS_INPUT: &str = "browser-address-input";
pub const TID_BROWSER_BACK_BUTTON: &str = "browser-back-button";
pub const TID_BROWSER_FORWARD_BUTTON: &str = "browser-forward-button";
pub const TID_BROWSER_REFRESH_BUTTON: &str = "browser-refresh-button";
pub const TID_BROWSER_RESPONSIVE_BUTTON: &str = "browser-responsive-button";
pub const TID_BROWSER_RESPONSIVE_VIEWPORT: &str = "browser-responsive-viewport";
pub const TID_BROWSER_RESPONSIVE_TOOLBAR: &str = "browser-responsive-toolbar";
pub const TID_BROWSER_RESPONSIVE_WIDTH_INPUT: &str = "browser-responsive-width-input";
pub const TID_BROWSER_RESPONSIVE_HEIGHT_INPUT: &str = "browser-responsive-height-input";
pub const TID_BROWSER_RESPONSIVE_ZOOM_SELECT: &str = "browser-responsive-zoom-select";
pub const TID_BROWSER_RESPONSIVE_ZOOM_OPTION: &str = "browser-responsive-zoom-option";
pub const TID_BROWSER_RESPONSIVE_SCALED_FRAME: &str = "browser-responsive-scaled-frame";
pub const TID_BROWSER_RESPONSIVE_RESIZE_LEFT: &str = "browser-responsive-resize-left";
pub const TID_BROWSER_RESPONSIVE_RESIZE_WIDTH: &str = "browser-responsive-resize-width";
pub const TID_BROWSER_RESPONSIVE_RESIZE_TOP: &str = "browser-responsive-resize-top";
pub const TID_BROWSER_RESPONSIVE_RESIZE_HEIGHT: &str = "browser-responsive-resize-height";
pub const TID_BROWSER_RESPONSIVE_RESIZE_CORNER_TOP_LEFT: &str =
    "browser-responsive-resize-corner-top-left";
pub const TID_BROWSER_RESPONSIVE_RESIZE_CORNER_TOP_RIGHT: &str =
    "browser-responsive-resize-corner-top-right";
pub const TID_BROWSER_RESPONSIVE_RESIZE_CORNER_BOTTOM_LEFT: &str =
    "browser-responsive-resize-corner-bottom-left";
pub const TID_BROWSER_RESPONSIVE_RESIZE_CORNER: &str = "browser-responsive-resize-corner";
pub const TID_BROWSER_ELEMENT_PICKER_BUTTON: &str = "browser-element-picker-button";
pub const TID_BROWSER_MORE_BUTTON: &str = "browser-more-button";
pub const TID_BROWSER_OPEN_EXTERNAL_ITEM: &str = "browser-open-external-item";
pub const TID_BROWSER_DEVTOOLS_BUTTON: &str = "browser-devtools-button";
pub const TID_BROWSER_WEBVIEW: &str = "browser-webview";
pub const TID_BROWSER_PERMISSION_PROMPTS: &str = "browser-permission-prompts";
pub const TID_BROWSER_PERMISSION_ALLOW_ONCE: &str = "browser-permission-allow-once";
pub const TID_BROWSER_PERMISSION_ALLOW_ALWAYS: &str = "browser-permission-allow-always";
pub const TID_BROWSER_PERMISSION_DENY: &str = "browser-permission-deny";
pub const TID_BROWSER_PERMISSION_DISMISS: &str = "browser-permission-dismiss";
pub const TID_BROWSER_LOAD_ERROR: &str = "browser-load-error";
pub const TID_BROWSER_LOAD_ERROR_CERT_HINT: &str = "browser-load-error-cert-hint";
pub const TID_PREVIEW_PANE: &str = "preview-pane";
pub const TID_PREVIEW_CLOSE_BUTTON: &str = "preview-close-button";
pub const TID_PREVIEW_PREV_BUTTON: &str = "preview-prev-button";
pub const TID_PREVIEW_NEXT_BUTTON: &str = "preview-next-button";
pub const TID_TOOL_CODE_VIEWER_BUTTON: &str = "tool-code-viewer-button";
pub const TID_TOOL_SUMMARY_TRIGGER: &str = "tool-summary-trigger";
// Terminal
pub const TID_TERMINAL: &str = "terminal";
// SSHDialog
pub const TID_SSH_CONNECT_TRIGGER: &str = "ssh-connect-trigger";
pub const TID_SSH_DIALOG: &str = "ssh-dialog";
pub const TID_REMOTE_KIND_SSH: &str = "remote-kind-ssh";
pub const TID_REMOTE_KIND_SERVER: &str = "remote-kind-server";
pub const TID_REMOTE_KIND_WSL: &str = "remote-kind-wsl";
pub const TID_REMOTE_KIND_DOCKER: &str = "remote-kind-docker";
pub const TID_SSH_HOST_INPUT: &str = "ssh-host-input";
pub const TID_SSH_PORT_INPUT: &str = "ssh-port-input";
pub const TID_SSH_USERNAME_INPUT: &str = "ssh-username-input";
pub const TID_SSH_CONFIG_ALIAS_SELECT: &str = "ssh-config-alias-select";
pub const TID_SSH_PASSWORD_INPUT: &str = "ssh-password-input";
pub const TID_SSH_PRIVATE_KEY_INPUT: &str = "ssh-private-key-input";
pub const TID_SSH_AUTH_PASSWORD: &str = "ssh-auth-password";
pub const TID_SSH_AUTH_PRIVATE_KEY: &str = "ssh-auth-private-key";
pub const TID_WSL_DISTRO_SELECT: &str = "wsl-distro-select";
pub const TID_WSL_USER_INPUT: &str = "wsl-user-input";
pub const TID_DOCKER_CONTAINER_SELECT: &str = "docker-container-select";
pub const TID_DOCKER_CONTAINER_INPUT: &str = "docker-container-input";
pub const TID_SERVER_URL_INPUT: &str = "server-url-input";
pub const TID_SERVER_NAME_INPUT: &str = "server-name-input";
pub const TID_SERVER_TOKEN_INPUT: &str = "server-token-input";
pub const TID_SERVER_WORKSPACE_PATH_INPUT: &str = "server-workspace-path-input";
pub const TID_SSH_CONNECT_BUTTON: &str = "ssh-connect-button";
pub const TID_SSH_CANCEL_BUTTON: &str = "ssh-cancel-button";
// Sidebar
pub const TID_SIDEBAR: &str = "sidebar";
pub const TID_WORKSPACE_OPEN_BUTTON: &str = "workspace-open-button";
pub const TID_WORKSPACE_LIST: &str = "workspace-list";
pub const TID_WORKSPACE_ITEM: &str = "workspace-item";
pub const TID_WORKSPACE_CLOSE: &str = "workspace-close";
pub const TID_CONVERSATION_SECTION: &str = "conversation-section";
pub const TID_PROJECT_SECTION: &str = "project-section";
pub const TID_CONVERSATION_NEW_TASK: &str = "conversation-new-task";
pub const TID_PROJECT_ADD: &str = "project-add";
pub const TID_COMPOSER_WORKSPACE_TRIGGER: &str = "composer-workspace-trigger";
pub const TID_COMPOSER_REMOTE_CONNECTION: &str = "composer-remote-connection";
pub const TID_COMPOSER_PROJECT_DETACH: &str = "composer-project-detach";
pub const TID_COMPOSER_WORK_OUTSIDE_PROJECT: &str = "composer-work-outside-project";
// ChatView
pub const TID_CHAT_VIEW: &str = "chat-view";
pub const TID_CHAT_MESSAGES: &str = "chat-messages";
pub const TID_CHAT_ERROR_BANNER: &str = "chat-error-banner";
pub const TID_CHAT_ERROR_DETAILS_BUTTON: &str = "chat-error-details-button";
pub const TID_CHAT_ERROR_HOOK_ICON: &str = "chat-error-hook-icon";
pub const TID_CHAT_EMPTY: &str = "chat-empty";
pub const TID_CHAT_INPUT: &str = "chat-input";
pub const TID_CHAT_ATTACHMENT_BUTTON: &str = "chat-attachment-button";
pub const TID_CHAT_ATTACHMENT_MENU_ITEM: &str = "chat-attachment-menu-item";
pub const TID_CHAT_SEND_BUTTON: &str = "chat-send-button";
pub const TID_CHAT_STOP_BUTTON: &str = "chat-stop-button";
pub const TID_CHAT_LOADING: &str = "chat-loading";
pub const TID_CHAT_SUMMARY_PANEL: &str = "chat-summary-panel";
pub const TID_CHAT_COMPACT_MARKER: &str = "chat-compact-marker";
pub const TID_CHAT_COMPACT_RETRY_BUTTON: &str = "chat-compact-retry-button";
pub const TID_CHAT_GOAL_VERIFICATION_MARKER: &str = "chat-goal-verification-marker";
pub const TID_CHAT_QUEUE_PANEL: &str = "chat-queue-panel";
pub const TID_CHAT_QUEUE_ITEM: &str = "chat-queue-item";
pub const TID_CHAT_QUEUE_ITEM_CONTENT: &str = "chat-queue-item-content";
pub const TID_CHAT_QUEUE_SEND_NOW_BUTTON: &str = "chat-queue-send-now-button";
pub const TID_CHAT_QUEUE_EDIT_BUTTON: &str = "chat-queue-edit-button";
pub const TID_CHAT_QUEUE_EDIT_INPUT: &str = "chat-queue-edit-input";
pub const TID_CHAT_QUEUE_EDIT_SAVE_BUTTON: &str = "chat-queue-edit-save-button";
pub const TID_CHAT_QUEUE_EDIT_CANCEL_BUTTON: &str = "chat-queue-edit-cancel-button";
pub const TID_CHAT_QUEUE_REMOVE_BUTTON: &str = "chat-queue-remove-button";
pub const TID_CHAT_QUEUE_DRAG_HANDLE: &str = "chat-queue-drag-handle";
pub const TID_CHAT_USER_MESSAGE: &str = "chat-user-message";
pub const TID_CHAT_ASSISTANT_MESSAGE: &str = "chat-assistant-message";
pub const TID_CHAT_ASSISTANT_HISTORY_TRIGGER: &str = "chat-assistant-history-trigger";
pub const TID_CHAT_ASSISTANT_HISTORY_CONTENT: &str = "chat-assistant-history-content";
pub const TID_CHAT_BACKGROUND_RESULT_TITLE: &str = "chat-background-result-title";
pub const TID_CHAT_TOOL_CALL_BLOCK: &str = "chat-tool-call-block";
pub const TID_CHAT_MESSAGE_EDIT_BUTTON: &str = "chat-message-edit-button";
pub const TID_CHAT_MESSAGE_EDIT_INPUT: &str = "chat-message-edit-input";
pub const TID_CHAT_MESSAGE_EDIT_SUBMIT: &str = "chat-message-edit-submit";
pub const TID_CHAT_MESSAGE_EDIT_CANCEL: &str = "chat-message-edit-cancel";
pub const TID_CHAT_MESSAGE_FORK_BUTTON: &str = "chat-message-fork-button";
pub const TID_CHAT_CHANGE_SUMMARY_TOGGLE_FILES_BUTTON: &str =
    "chat-change-summary-toggle-files-button";
pub const TID_PROMPT_SUGGESTION_PANEL: &str = "prompt-suggestion-panel";
pub const TID_PROMPT_SUGGESTION_SECTION: &str = "prompt-suggestion-section";
pub const TID_PROMPT_SUGGESTION_OPTION: &str = "prompt-suggestion-option";
pub const TID_PROMPT_SUGGESTION_STATUS: &str = "prompt-suggestion-status";
// TaskList
pub const TID_TASK_LIST: &str = "task-list";
pub const TID_TASK_NEW_BUTTON: &str = "task-new-button";
pub const TID_TASK_ITEM: &str = "task-item";
pub const TID_TASK_EMPTY: &str = "task-empty";
pub const TID_TASK_ARCHIVE: &str = "task-archive";
pub const TID_TASK_SETTINGS_BUTTON: &str = "task-settings-button";
// Settings
pub const TID_SETTINGS_PAGE: &str = "settings-page";
pub const TID_SETTINGS_BACK_BUTTON: &str = "settings-back-button";
pub const TID_SETTINGS_SECTION_NAV: &str = "settings-section-nav";
pub const TID_SETTINGS_NATIVE_SEARCH_SWITCH: &str = "settings-native-search-switch";
pub const TID_SETTINGS_DATA_BASE_DIR_INPUT: &str = "settings-data-base-dir-input";
pub const TID_SETTINGS_DATA_BASE_DIR_BROWSE: &str = "settings-data-base-dir-browse";
pub const TID_SETTINGS_DATA_BASE_DIR_SAVE: &str = "settings-data-base-dir-save";
pub const TID_SETTINGS_DATA_BASE_DIR_STATUS: &str = "settings-data-base-dir-status";
pub const TID_RESOURCE_MANAGER_TAB: &str = "resource-manager-tab";
pub const TID_RESOURCE_MANAGER_STORAGE_SECTION: &str = "resource-manager-storage-section";
pub const TID_RESOURCE_MANAGER_STORAGE_TOTAL: &str = "resource-manager-storage-total";
pub const TID_RESOURCE_MANAGER_STORAGE_STATUS: &str = "resource-manager-storage-status";
pub const TID_RESOURCE_MANAGER_STORAGE_RESCAN: &str = "resource-manager-storage-rescan";
pub const TID_RESOURCE_MANAGER_STORAGE_DISK_CARD: &str = "resource-manager-storage-disk-card";
pub const TID_RESOURCE_MANAGER_STORAGE_ROOT: &str = "resource-manager-storage-root";
pub const TID_RESOURCE_MANAGER_STORAGE_CATEGORY_ROW: &str = "resource-manager-storage-category-row";
pub const TID_RESOURCE_MANAGER_STORAGE_CATEGORY_SIZE: &str =
    "resource-manager-storage-category-size";
pub const TID_RESOURCE_MANAGER_STORAGE_CATEGORY_CLEAN: &str =
    "resource-manager-storage-category-clean";
pub const TID_RESOURCE_MANAGER_STORAGE_DETAIL: &str = "resource-manager-storage-detail";
pub const TID_RESOURCE_MANAGER_STORAGE_DETAIL_BACK: &str = "resource-manager-storage-detail-back";
pub const TID_RESOURCE_MANAGER_STORAGE_DETAIL_ENTRY: &str = "resource-manager-storage-detail-entry";
pub const TID_RESOURCE_MANAGER_STORAGE_CONFIRM_DIALOG: &str =
    "resource-manager-storage-confirm-dialog";
pub const TID_RESOURCE_MANAGER_STORAGE_CONFIRM_ACCEPT: &str =
    "resource-manager-storage-confirm-accept";
pub const TID_RESOURCE_MANAGER_STORAGE_CONFIRM_CANCEL: &str =
    "resource-manager-storage-confirm-cancel";
pub const TID_SETTINGS_MEMORY_SWITCH: &str = "settings-memory-switch";
pub const TID_SETTINGS_MEMORY_REFRESH: &str = "settings-memory-refresh";
pub const TID_SETTINGS_MEMORY_SCOPE_TRIGGER: &str = "settings-memory-scope-trigger";
pub const TID_SETTINGS_MEMORY_SCOPE_ICON: &str = "settings-memory-scope-icon";
pub const TID_SETTINGS_MEMORY_COUNT: &str = "settings-memory-count";
pub const TID_SETTINGS_MEMORY_SEARCH_INPUT: &str = "settings-memory-search-input";
pub const TID_SETTINGS_MEMORY_SEARCH_CLEAR: &str = "settings-memory-search-clear";
pub const TID_SETTINGS_MEMORY_BACK_PROJECTS: &str = "settings-memory-back-projects";
pub const TID_SETTINGS_MEMORY_BACK_MEMORIES: &str = "settings-memory-back-memories";
pub const TID_SETTINGS_MEMORY_WORKSPACE: &str = "settings-memory-workspace";
pub const TID_SETTINGS_MEMORY_FILE: &str = "settings-memory-file";
pub const TID_SETTINGS_MEMORY_FILE_ICON: &str = "settings-memory-file-icon";
pub const TID_SETTINGS_MEMORY_FILE_NAME: &str = "settings-memory-file-name";
pub const TID_SETTINGS_MEMORY_FILE_UPDATED_AT: &str = "settings-memory-file-updated-at";
pub const TID_SETTINGS_MEMORY_FILE_EDITOR_ACTIONS: &str = "settings-memory-file-editor-actions";
pub const TID_SETTINGS_MEMORY_PREVIEW: &str = "settings-memory-preview";
pub const TID_SETTINGS_ASK_USER_QUESTION_AUTO_RESOLUTION_SWITCH: &str =
    "settings-ask-user-question-auto-resolution-switch";
pub const TID_SETTINGS_LOCALE_SELECT_TRIGGER: &str = "settings-locale-select-trigger";
pub const TID_SETTINGS_LOCALE_SELECT_ITEM: &str = "settings-locale-select-item";
pub const TID_MCP_SERVER_ROW: &str = "mcp-server-row";
pub const TID_PLUGIN_MCP_SERVER_ROW: &str = "plugin-mcp-server-row";
pub const TID_MCP_OPEN_AUTHORIZATION_BUTTON: &str = "mcp-open-authorization-button";
pub const TID_SUBAGENT_ROW: &str = "subagent-row";
pub const TID_SUBAGENT_BUILT_IN_MODEL_TRIGGER: &str = "subagent-built-in-model-trigger";
pub const TID_SETTINGS_USAGE_TAB: &str = "settings-usage-tab";
pub const TID_SIDEBAR_USAGE_REMAINING_TRIGGER: &str = "sidebar-usage-remaining-trigger";
pub const TID_SIDEBAR_CODING_PLAN_USAGE_BUTTON: &str = "sidebar-coding-plan-usage-button";
// Model Provider Settings
pub const TID_MODEL_PROVIDER_ADD_PROVIDER_BUTTON: &str = "model-provider-add-provider-button";
pub const TID_MODEL_PROVIDER_TEMPLATE_PICKER: &str = "model-provider-template-picker";
pub const TID_MODEL_PROVIDER_TEMPLATE_ITEM: &str = "model-provider-template-item";
pub const TID_MODEL_PROVIDER_TEMPLATE_BACK_BUTTON: &str = "model-provider-template-back-button";
pub const TID_MODEL_PROVIDER_NAV_ITEM: &str = "model-provider-nav-item";
pub const TID_MODEL_PROVIDER_CONNECTION_MODE_TRIGGER: &str =
    "model-provider-connection-mode-trigger";
pub const TID_MODEL_PROVIDER_START_PLAN_COUNT_SHORTCUT: &str =
    "model-provider-start-plan-count-shortcut";
pub const TID_MODEL_PROVIDER_START_PLAN_SWITCH_PREFIX: &str =
    "model-provider-start-plan-switch-prefix";
pub const TID_MODEL_PROVIDER_CONNECTION_MODE_ITEM: &str = "model-provider-connection-mode-item";
pub const TID_MODEL_PROVIDER_API_KEY_INPUT: &str = "model-provider-api-key-input";
pub const TID_MODEL_PROVIDER_DETECT_MODELS_BUTTON: &str = "model-provider-detect-models-button";
pub const TID_MODEL_PROVIDER_NAME_EDIT_BUTTON: &str = "model-provider-name-edit-button";
pub const TID_MODEL_PROVIDER_NAME_INPUT: &str = "model-provider-name-input";
pub const TID_MODEL_PROVIDER_BASE_URL_INPUT: &str = "model-provider-base-url-input";
pub const TID_MODEL_PROVIDER_API_FORMAT_TRIGGER: &str = "model-provider-api-format-trigger";
pub const TID_MODEL_PROVIDER_API_FORMAT_ITEM: &str = "model-provider-api-format-item";
pub const TID_MODEL_PROVIDER_MODEL_INPUT: &str = "model-provider-model-input";
pub const TID_ORCAROUTER_SPEC: &str = "orcarouter-auth-methods";
pub const TID_MODEL_PROVIDER_MODEL_DELETE_BUTTON: &str = "model-provider-model-delete-button";
pub const TID_MODEL_PROVIDER_ADD_MODEL_BUTTON: &str = "model-provider-add-model-button";
// Chat Toolbar
pub const TID_CHAT_MODEL_SELECT_TRIGGER: &str = "chat-model-select-trigger";
pub const TID_CHAT_MODEL_SELECT_GROUP: &str = "chat-model-select-group";
pub const TID_CHAT_MODEL_SELECT_ITEM: &str = "chat-model-select-item";
pub const TID_CHAT_THOUGHT_LEVEL_SELECT_TRIGGER: &str = "chat-thought-level-select-trigger";
pub const TID_CHAT_THOUGHT_LEVEL_SELECT_ITEM: &str = "chat-thought-level-select-item";
pub const TID_CHAT_MODE_SELECT_TRIGGER: &str = "chat-mode-select-trigger";
pub const TID_CHAT_MODE_SELECT_ITEM: &str = "chat-mode-select-item";
pub const TID_CHAT_CONTEXT_USAGE_TRIGGER: &str = "chat-context-usage-trigger";
pub const TID_CHAT_REASONING_TRIGGER: &str = "chat-reasoning-trigger";
pub const TID_CHAT_REASONING_CONTENT: &str = "chat-reasoning-content";
// Workspace
pub const TID_WORKSPACE_HEADER: &str = "workspace-header";
pub const TID_WORKSPACE_TITLE: &str = "workspace-title";
pub const TID_WORKSPACE_PATH: &str = "workspace-path";
pub const TID_WORKSPACE_MORE_BUTTON: &str = "workspace-more-button";
pub const TID_WORKSPACE_HELP_MENU_TRIGGER: &str = "workspace-help-menu-trigger";
pub const TID_WORKSPACE_HELP_MENU_RESOURCE_MANAGER: &str = "workspace-help-menu-resource-manager";
pub const TID_WORKSPACE_FILE_TREE_BUTTON: &str = "workspace-file-tree-button";
pub const TID_WORKSPACE_FILE_TREE_PANEL: &str = "workspace-file-tree-panel";
pub const TID_WORKSPACE_FILE_TREE_REFRESH_BUTTON: &str = "workspace-file-tree-refresh-button";
pub const TID_WORKSPACE_FILE_TREE_ROW: &str = "workspace-file-tree-row";
// SSH error prompt
pub const TID_SSH_ERROR: &str = "ssh-error";
pub const TID_SSH_SUCCESS: &str = "ssh-success";
// The V4 session pane (protocol-v4 vertical slice; the locating protocol has a paneId dimension:
// two panes of the same session are told apart by the paneId suffix)
pub const TID_V4_SESSION_PANE: &str = "v4-session-pane";
pub const TID_V4_TIMELINE: &str = "v4-timeline";
pub const TID_V4_TIMELINE_EMPTY: &str = "v4-timeline-empty";
pub const TID_V4_ROW: &str = "v4-row";
pub const TID_V4_WORKSPACE_HOOK_PENDING_BANNER: &str = "v4-workspace-hook-pending-banner";
pub const TID_V4_WORKSPACE_HOOK_PENDING_REVIEW: &str = "v4-workspace-hook-pending-review";
pub const TID_V4_WORKSPACE_HOOK_PENDING_DISMISS: &str = "v4-workspace-hook-pending-dismiss";
pub const TID_V4_COMPOSER: &str = "v4-composer";
pub const TID_V4_COMPOSER_INPUT: &str = "v4-composer-input";
pub const TID_V4_COMPOSER_BACKGROUND_WORK_TRIGGER: &str = "v4-composer-background-work-trigger";
pub const TID_V4_COMPOSER_CUA_ENTRY: &str = "v4-composer-cua-entry";
pub const TID_V4_COMPOSER_SEND: &str = "v4-composer-send";
pub const TID_V4_COMPOSER_CLEAR_QUEUE_SEND: &str = "v4-composer-clear-queue-send";
pub const TID_V4_COMPOSER_KEEP_QUEUE_SEND: &str = "v4-composer-keep-queue-send";
pub const TID_V4_PAUSED_QUEUE_SEND_DIALOG: &str = "v4-paused-queue-send-dialog";
pub const TID_V4_ATTACHMENT: &str = "v4-attachment";
pub const TID_V4_ATTACHMENT_UPLOAD_PROGRESS: &str = "v4-attachment-upload-progress";
pub const TID_V4_ATTACHMENT_UPLOAD_RETRY: &str = "v4-attachment-upload-retry";
pub const TID_V4_STOP: &str = "v4-stop";
pub const TID_V4_FORK: &str = "v4-fork";
pub const TID_V4_RETRY: &str = "v4-retry";
pub const TID_V4_FEEDBACK_LIKE: &str = "v4-feedback-like";
pub const TID_V4_FEEDBACK_DISLIKE: &str = "v4-feedback-dislike";
pub const TID_V4_HOOK_DETAILS_TRIGGER: &str = "v4-hook-details-trigger";
pub const TID_V4_HOOK_DETAILS_CONTENT: &str = "v4-hook-details-content";
pub const TID_V4_EDIT: &str = "v4-edit";
pub const TID_V4_EDIT_INPUT: &str = "v4-edit-input";
pub const TID_V4_EDIT_SUBMIT: &str = "v4-edit-submit";
pub const TID_V4_EDIT_CANCEL: &str = "v4-edit-cancel";
pub const TID_V4_EDIT_ATTACHMENT_REMOVE: &str = "v4-edit-attachment-remove";
pub const TID_V4_EDIT_REWIND_WORKSPACE: &str = "v4-edit-rewind-workspace";
pub const TID_V4_EDIT_WORKSPACE_CONFLICT_DIALOG: &str = "v4-edit-workspace-conflict-dialog";
pub const TID_V4_EDIT_WORKSPACE_CONFLICT_CONVERSATION_ONLY: &str =
    "v4-edit-workspace-conflict-conversation-only";
pub const TID_V4_QUEUE: &str = "v4-queue";
pub const TID_V4_QUEUE_PAUSED_BANNER: &str = "v4-queue-paused-banner";
pub const TID_V4_QUEUE_RESUME: &str = "v4-queue-resume";
pub const TID_V4_QUEUE_ITEM: &str = "v4-queue-item";
pub const TID_V4_QUEUE_ITEM_DELETE: &str = "v4-queue-item-delete";
pub const TID_V4_QUEUE_ITEM_EDIT: &str = "v4-queue-item-edit";
pub const TID_V4_QUEUE_ITEM_SEND_NOW: &str = "v4-queue-item-send-now";
pub const TID_V4_QUEUE_ITEM_UP: &str = "v4-queue-item-up";
pub const TID_V4_AUTODRAIN_TOGGLE: &str = "v4-autodrain-toggle";
pub const TID_V4_FOLLOWUP_TOGGLE: &str = "v4-followup-toggle";
pub const TID_V4_SESSION_TITLE: &str = "v4-session-title";
pub const TID_V4_RENAME_INPUT: &str = "v4-rename-input";
pub const TID_V4_RENAME_SUBMIT: &str = "v4-rename-submit";
pub const TID_V4_GOAL_BANNER: &str = "v4-goal-banner";
pub const TID_V4_DELETE_SESSION: &str = "v4-delete-session";
pub const TID_V4_BACKGROUND_WORKS: &str = "v4-background-works";
pub const TID_V4_BACKGROUND_WORK_ITEM: &str = "v4-background-work-item";
pub const TID_V4_BACKGROUND_WORK_CANCEL: &str = "v4-background-work-cancel";
pub const TID_V4_MODEL_CONFIG: &str = "v4-model-config";
// v4-model-provider-input / v4-model-model-input / v4-model-thought-input / v4-model-apply (the
// debug form) are retired: model switching is carried by TID_CHAT_MODEL_SELECT_* /
// TID_CHAT_THOUGHT_LEVEL_SELECT_* of the composer toolbar.
pub const TID_V4_RETRY_SUBSCRIBE: &str = "v4-retry-subscribe";
pub const TID_V4_USER_INPUT_DIALOG: &str = "v4-user-input-dialog";
pub const TID_V4_USER_INPUT_OPTION: &str = "v4-user-input-option";
pub const TID_V4_USER_INPUT_TEXT: &str = "v4-user-input-text";
pub const TID_V4_TIMELINE_BOTTOM: &str = "v4-timeline-bottom";
pub const TID_V4_PANE_SHELL: &str = "v4-pane-shell";
pub const TID_V4_SPLIT_OPEN: &str = "v4-split-open";
pub const TID_V4_SPLIT_DOWN: &str = "v4-split-down";
pub const TID_V4_SPLIT_CLOSE: &str = "v4-split-close";
pub const TID_V4_SPLIT_DIVIDER: &str = "v4-split-divider";
pub const TID_V4_PANE_WORKSPACE_BADGE: &str = "v4-pane-workspace-badge";
pub const TID_V4_TIMELINE_LOAD_OLDER: &str = "v4-timeline-load-older";
pub const TID_V4_TURN_NAVIGATOR: &str = "v4-turn-navigator";
pub const TID_V4_TURN_NAVIGATOR_ITEM: &str = "v4-turn-navigator-item";
pub const TID_V4_TURN_NAVIGATOR_TOOLTIP: &str = "v4-turn-navigator-tooltip";
pub const TID_V4_SUBAGENT_TOGGLE: &str = "v4-subagent-toggle";
pub const TID_V4_SUBAGENT_DRILLDOWN: &str = "v4-subagent-drilldown";
pub const TID_V4_SUBAGENT_OPEN_SPLIT: &str = "v4-subagent-open-split";
pub const TID_V4_SUBAGENT_OPEN_SIDE_PANE: &str = "v4-subagent-open-side-pane";
pub const TID_V4_ROW_ATTACHMENTS: &str = "v4-row-attachments";
// Plugin store
pub const TID_PLUGIN_STORE_BROWSE: &str = "plugin-store-browse";
// Automations / scheduled tasks
pub const TID_AUTOMATIONS_OPEN: &str = "automations-open";
pub const TID_AUTOMATIONS_LIST: &str = "automations-list";
pub const TID_AUTOMATIONS_STATUS_FILTER: &str = "automations-status-filter";
pub const TID_AUTOMATION_CREATE_MENU: &str = "automation-create-menu";
pub const TID_AUTOMATION_CREATE_MANUALLY: &str = "automation-create-manually";
pub const TID_AUTOMATION_CARD: &str = "automation-card";
// Off-peak tasks (an independent surface)
pub const TID_OFFPEAK_CREATE_BUTTON: &str = "offpeak-create-button";
pub const TID_OFFPEAK_CARD: &str = "offpeak-card";
pub const TID_OFFPEAK_CARD_SESSION: &str = "offpeak-card-session";
pub const TID_OFFPEAK_CARD_MENU: &str = "offpeak-card-menu";
pub const TID_OFFPEAK_EDIT_VIEW: &str = "offpeak-edit-view";
pub const TID_OFFPEAK_EDIT_SUBMIT: &str = "offpeak-edit-submit";
pub const TID_OFFPEAK_FORM_TITLE: &str = "offpeak-form-title";
pub const TID_OFFPEAK_FORM_INSTRUCTIONS: &str = "offpeak-form-instructions";
pub const TID_OFFPEAK_ACTION_PAUSE: &str = "offpeak-action-pause";
pub const TID_OFFPEAK_ACTION_CONTINUE: &str = "offpeak-action-continue";
pub const TID_OFFPEAK_ACTION_DELETE: &str = "offpeak-action-delete";
pub const TID_OFFPEAK_TAB: &str = "offpeak-tab";
pub const TID_AUTOMATION_CARD_MENU: &str = "automation-card-menu";
pub const TID_AUTOMATION_ACTION_TOGGLE: &str = "automation-action-toggle";
pub const TID_AUTOMATION_ACTION_DELETE: &str = "automation-action-delete";
pub const TID_AUTOMATION_FORM_TITLE: &str = "automation-form-title";
pub const TID_AUTOMATION_FORM_PROMPT: &str = "automation-form-prompt";
pub const TID_AUTOMATION_FORM_SUBMIT: &str = "automation-form-submit";
pub const TID_AUTOMATION_RUN_NOW: &str = "automation-run-now";
pub const TID_AUTOMATION_EDIT_BACK: &str = "automation-edit-back";
// The schedule builder / custom repeat / yearly month-day picker (stable e2e anchors)
pub const TID_AUTOMATION_FREQUENCY_SELECT: &str = "automation-frequency-select";
pub const TID_AUTOMATION_FREQUENCY_OPTION: &str = "automation-frequency-option";
pub const TID_AUTOMATION_CUSTOM_UNIT_SELECT: &str = "automation-custom-unit-select";
pub const TID_AUTOMATION_CUSTOM_UNIT_OPTION: &str = "automation-custom-unit-option";
pub const TID_AUTOMATION_CUSTOM_INTERVAL_SELECT: &str = "automation-custom-interval-select";
pub const TID_AUTOMATION_CUSTOM_INTERVAL_INCREMENT: &str = "automation-custom-interval-increment";
pub const TID_AUTOMATION_CUSTOM_INTERVAL_DECREMENT: &str = "automation-custom-interval-decrement";
pub const TID_AUTOMATION_CUSTOM_INTERVAL_OPTION: &str = "automation-custom-interval-option";
pub const TID_AUTOMATION_CUSTOM_REPEAT_EDIT: &str = "automation-custom-repeat-edit";
pub const TID_AUTOMATION_CUSTOM_CONFIRM: &str = "automation-custom-confirm";
pub const TID_AUTOMATION_YEAR_MONTHDAY: &str = "automation-year-monthday";
pub const TID_AUTOMATION_YEAR_MONTH_OPTION: &str = "automation-year-month-option";
pub const TID_AUTOMATION_YEAR_DAY_OPTION: &str = "automation-year-day-option";
pub const TID_AUTOMATION_SCHEDULE_PREVIEW: &str = "automation-schedule-preview";
pub const TID_AUTOMATION_SCHEDULE_ADD: &str = "automation-schedule-add";
pub const TID_AUTOMATION_SCHEDULE_DELETE: &str = "automation-schedule-delete";
pub const TID_CRON_CREATE_CARD: &str = "cron-create-card";
pub const TID_CRON_CREATE_OPEN: &str = "cron-create-open";
pub const TID_OFFPEAK_CREATE_CARD: &str = "offpeak-create-card";
pub const TID_OFFPEAK_CREATE_OPEN: &str = "offpeak-create-open";
pub const TID_CONFIRM_DIALOG_CONFIRM: &str = "confirm-dialog-confirm";
pub const TID_MANUAL_CLAIM_PLAN_BANNER: &str = "manual-claim-plan-banner";
pub const TID_PLUGIN_UI_CARD: &str = "plugin-ui-card";
pub const TID_PLUGIN_UI_OPEN_SIDE_PANE: &str = "plugin-ui-open-side-pane";
pub const TID_PLUGIN_UI_WEBVIEW: &str = "plugin-ui-webview";
pub const TID_START_PLAN_RECOMMENDATION_DIALOG: &str = "start-plan-recommendation-dialog";
pub const TID_FEEDBACK_LOGS_OPT_IN: &str = "feedback-logs-opt-in";
// Test ids added by upstream v3.16.1
pub const TID_LOGIN_MENU_ITEM: &str = "login-menu-item";
pub const TID_PROJECT_PINNED_TASKS: &str = "project-pinned-tasks";
pub const TID_REMOTE_NEW_CONNECTION_PREVIEW: &str = "remote-new-connection-preview";
pub const TID_REMOTE_PROJECT_HOST: &str = "remote-project-host";
pub const TID_SETTINGS_TOOL_SEARCH_OPTION: &str = "settings-tool-search-option";
pub const TID_SETTINGS_TOOL_SEARCH_SELECT: &str = "settings-tool-search-select";
pub const TID_SSH_CONFIG_ALIAS_CHIP: &str = "remote-ssh-config-alias-chip";
pub const TID_SSH_CONFIG_IMPORT: &str = "remote-ssh-config-import";
pub const TID_VIRTUAL_PROJECT_ACTIONS: &str = "virtual-project-actions";
pub const TID_VIRTUAL_PROJECT_ACTION_PREFIX: &str = "virtual-project";
pub const TID_VIRTUAL_PROJECT_ADD: &str = "virtual-project-add";
pub const TID_VIRTUAL_PROJECT_CREATE_TASK: &str = "virtual-project-create-task";
pub const TID_VIRTUAL_PROJECT_FILES: &str = "virtual-project-files";
pub const TID_VIRTUAL_PROJECT_MENU: &str = "virtual-project-menu";
pub const TID_VIRTUAL_PROJECT_NEW_TASK: &str = "virtual-project-new-task";
pub const TID_VIRTUAL_PROJECT_ROW: &str = "virtual-project-row";
pub const TID_VIRTUAL_PROJECT_TASKS: &str = "virtual-project-tasks";
pub const TID_VIRTUAL_PROJECT_TOGGLE: &str = "virtual-project-toggle";
pub const TID_VIRTUAL_PROJECT_UNREAD: &str = "virtual-project-unread";

/// The test id of a dynamic element: its base with a suffix, such as `file-tree-item-/home/user`.
pub fn test_id(base: &str, suffix: &str) -> String {
    format!("{base}-{suffix}")
}

/// The test id of an action on a project's row. With `context`, `create-task` and the actions
/// that begin with `files-` get `context-` before their id.
pub fn virtual_project_action_test_id(action_id: &str, context: bool) -> String {
    let scoped = context && (action_id.starts_with("files-") || action_id == "create-task");
    let scope = if scoped { "context-" } else { "" };
    format!("{TID_VIRTUAL_PROJECT_ACTION_PREFIX}-{scope}{action_id}")
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// The rows of lanes/t23/test_ids_probe.ts; no context given is `false`.
    #[test]
    fn test_ids_match_the_rows() {
        let rows = include_str!("../../../lanes/t23/test_ids_probe.out");
        let mut failed = Vec::new();
        let mut count = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let first = row["args"][0].as_str().expect("a text");
            let answer = if row["fn"] == "testId" {
                test_id(first, row["args"][1].as_str().expect("a text"))
            } else {
                virtual_project_action_test_id(first, row["args"][1].as_bool().unwrap_or(false))
            };
            count += 1;
            if row["answer"] != answer.as_str() {
                failed.push(row["args"].to_string());
            }
        }
        assert!(failed.is_empty(), "failed: {failed:?}");
        assert_eq!(count, 10);
    }
}
