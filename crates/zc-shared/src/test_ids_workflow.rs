//! Port of `packages/shared/src/test-ids-workflow.ts`: the test ids of dynamic workflows.
//!
//! test-ids.ts had reached the oxlint max-lines limit (400 lines), so the whole workflow family
//! was split out; it is still exported from the `@zcode/shared` barrel, so the import paths of
//! the consumers did not change.

// The GUI hub of saved workflows.
/// `"automations-page-tab"`.
pub const TID_AUTOMATIONS_PAGE_TAB: &str = "automations-page-tab";
/// `"workflows-list"`.
pub const TID_WORKFLOWS_LIST: &str = "workflows-list";
/// `"workflows-empty"`.
pub const TID_WORKFLOWS_EMPTY: &str = "workflows-empty";
/// `"workflows-refresh"`.
pub const TID_WORKFLOWS_REFRESH: &str = "workflows-refresh";
/// `"workflows-create-via-chat"`.
pub const TID_WORKFLOWS_CREATE_VIA_CHAT: &str = "workflows-create-via-chat";
/// `"workflow-project-group"`.
pub const TID_WORKFLOW_PROJECT_GROUP: &str = "workflow-project-group";
/// `"workflow-global-group"`.
pub const TID_WORKFLOW_GLOBAL_GROUP: &str = "workflow-global-group";
/// `"workflow-card"`.
pub const TID_WORKFLOW_CARD: &str = "workflow-card";
/// `"workflow-card-run"`.
pub const TID_WORKFLOW_CARD_RUN: &str = "workflow-card-run";
/// `"workflow-card-menu"`.
pub const TID_WORKFLOW_CARD_MENU: &str = "workflow-card-menu";
/// `"workflow-action-delete"`.
pub const TID_WORKFLOW_ACTION_DELETE: &str = "workflow-action-delete";
/// `"workflow-launch-dialog"`.
pub const TID_WORKFLOW_LAUNCH_DIALOG: &str = "workflow-launch-dialog";
/// The only scrolling part of the argument dialog ("run in" plus the argument fields); the
/// header and the footer (description, error area, buttons) are outside it.
pub const TID_WORKFLOW_LAUNCH_FIELDS: &str = "workflow-launch-fields";
/// `"workflow-launch-arg"`.
pub const TID_WORKFLOW_LAUNCH_ARG: &str = "workflow-launch-arg";
/// `"workflow-launch-target"`.
pub const TID_WORKFLOW_LAUNCH_TARGET: &str = "workflow-launch-target";
/// `"workflow-launch-submit"`.
pub const TID_WORKFLOW_LAUNCH_SUBMIT: &str = "workflow-launch-submit";
/// Direct launch: the inline error area of the argument dialog. What grows at the top of the
/// conversation is the ordinary end-of-turn run card.
pub const TID_WORKFLOW_LAUNCH_ERROR: &str = "workflow-launch-error";
/// The end-of-turn run card; suffix = `${turnKey}-${toolCallId}`.
pub const TID_CHAT_WORKFLOW_RUN_DIGEST: &str = "workflow-run-digest";
/// `"workflow-action-move"`.
pub const TID_WORKFLOW_ACTION_MOVE: &str = "workflow-action-move";
/// `"workflow-move-dialog"`.
pub const TID_WORKFLOW_MOVE_DIALOG: &str = "workflow-move-dialog";
/// `"workflow-move-dialog-target"`.
pub const TID_WORKFLOW_MOVE_DIALOG_TARGET: &str = "workflow-move-dialog-target";
/// `"workflow-move-dialog-submit"`.
pub const TID_WORKFLOW_MOVE_DIALOG_SUBMIT: &str = "workflow-move-dialog-submit";
/// `"workflow-detail"`.
pub const TID_WORKFLOW_DETAIL: &str = "workflow-detail";
/// `"workflow-detail-run"`.
pub const TID_WORKFLOW_DETAIL_RUN: &str = "workflow-detail-run";
/// `"workflow-detail-menu"`.
pub const TID_WORKFLOW_DETAIL_MENU: &str = "workflow-detail-menu";
/// The ownership tag beside the detail page title: the project name or "global". The
/// breadcrumb has no project level; ownership is stated only here.
pub const TID_WORKFLOW_DETAIL_PROJECT: &str = "workflow-detail-project";
/// `"workflow-detail-tab"`.
pub const TID_WORKFLOW_DETAIL_TAB: &str = "workflow-detail-tab";
/// `"workflow-detail-description"`.
pub const TID_WORKFLOW_DETAIL_DESCRIPTION: &str = "workflow-detail-description";
/// `"workflow-detail-when-to-use"`.
pub const TID_WORKFLOW_DETAIL_WHEN_TO_USE: &str = "workflow-detail-when-to-use";
/// `"workflow-detail-script"`.
pub const TID_WORKFLOW_DETAIL_SCRIPT: &str = "workflow-detail-script";
/// `"workflow-meta-save"`.
pub const TID_WORKFLOW_META_SAVE: &str = "workflow-meta-save";
/// `"workflow-meta-discard"`.
pub const TID_WORKFLOW_META_DISCARD: &str = "workflow-meta-discard";
/// `"workflow-run-row"`.
pub const TID_WORKFLOW_RUN_ROW: &str = "workflow-run-row";

// The four surfaces of user-facing artifacts.
//
// Terminology: an artifact here is an output the script **publishes for the user to see**
// through `artifact.*` (a file / markdown / board), not the namesake "top-level return value of
// the script" of the engine-internal `RunSettlement.artifact`.
//
// Only the four **entry-level** items live here (section, card, tab root, chip): they are the
// footholds of the desktop e2e, and a literal written twice in two places drifts sooner or
// later. The version stepper inside the section, the body kinds and the header actions stay
// literals inside the components, the same habit as the other sections of the run detail page
// (`workflow-run-questions` and so on).
/// `"workflow-run-artifacts"`.
pub const TID_WORKFLOW_ARTIFACTS_SECTION: &str = "workflow-run-artifacts";
/// `"workflow-run-artifacts-toggle"`.
pub const TID_WORKFLOW_ARTIFACTS_TOGGLE: &str = "workflow-run-artifacts-toggle";
/// `"workflow-run-artifact-card"`.
pub const TID_WORKFLOW_ARTIFACT_CARD: &str = "workflow-run-artifact-card";
/// The root node of the `workflow-artifact` side pane tab.
pub const TID_WORKFLOW_ARTIFACT_PANE: &str = "workflow-artifact-pane";
/// The chip on the hub (run history rows / the "recent artifacts" of the detail page).
pub const TID_WORKFLOW_ARTIFACT_CHIP: &str = "workflow-run-artifact-chip";
/// The chip on the collapsed header of the terminal notification row in a conversation:
/// **deliberately a different id** from the hub one, because the payloads come from different
/// sources and the e2e must be able to point separately at "chips appeared on the notification
/// row" and "chips appeared on the hub history row".
pub const TID_CHAT_WORKFLOW_ARTIFACT_CHIP: &str = "workflow-notification-artifact-chip";

// The dynamic workflow mode settings row and the jump to the hub
// (docs/dynamic-workflow/launch.md "The user's choice").
/// `"settings-dynamic-workflow-mode-trigger"`.
pub const TID_SETTINGS_DYNAMIC_WORKFLOW_MODE_TRIGGER: &str =
    "settings-dynamic-workflow-mode-trigger";
/// The dynamic suffix is the mode (disabled / onDemand / alwaysOn).
pub const TID_SETTINGS_DYNAMIC_WORKFLOW_MODE_ITEM: &str = "settings-dynamic-workflow-mode-item";
/// `"workflows-open-settings"`.
pub const TID_WORKFLOWS_OPEN_SETTINGS: &str = "workflows-open-settings";
