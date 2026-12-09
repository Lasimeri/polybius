// Probe (lane t13, first run): the pure helpers of runtime/helpers/rewind.ts and the status
// text of formatRewindStatus, imported from the reference build tree and run as they are.
// Run from lanes/t13/scratch: HOME=$PWD ../../../x js <absolute path of this file>
const core = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const h = await import(`${core}/runtime/helpers/rewind.ts`);

const reasons = [
  "no_checkpoint_available",
  "target_checkpoint_not_found",
  "target_message_not_found",
  "target_message_is_not_user_prompt",
  "conversation_rewind_requires_session_store",
  "artifact_store_not_configured",
  "file_system_port_not_configured",
  "checkpoint_snapshot_unavailable",
  "target_covered_by_compact_requires_fork",
  "something_else",
];
const unavailable: string[][] = [];
for (const reason of reasons) {
  unavailable.push([
    reason,
    h.formatUnavailableRewindResponse(reason),
    h.formatUnavailableRewindResponse(reason, "cp_1"),
    h.formatUnavailableRewindResponse(reason, "cp_1", "msg_9"),
    h.formatUnavailableRewindResponse(reason, undefined, "msg_9"),
  ]);
}

const checkpoint = {
  checkpointId: "cp_1",
  messageId: "msg_1",
  targetMessageId: "msg_0",
  scope: "workspace",
  snapshotRef: "artifact://snap",
};
const restoredFiles = [
  { action: "restore", path: "/w/a.txt", bytesWritten: 3 },
  { action: "delete", path: "/w/b.txt" },
];
const events = [
  { type: "checkpoint_created", payload: checkpoint },
  { type: "turn_started", payload: {} },
  {
    type: "checkpoint_created",
    payload: { checkpointId: "cp_2", messageId: "msg_2", scope: "conversation", snapshotRef: "s2" },
  },
];

const text = (text: string, synthetic?: boolean) => ({ type: "text", text, synthetic });
const preview = [
  h.previewTextFromMessage({ info: { id: "m" }, parts: [text("  hello \n\t world  ")] }),
  h.previewTextFromMessage({ info: { id: "m" }, parts: [text("synthetic one", true), text("real one")] }),
  h.previewTextFromMessage({ info: { id: "m" }, parts: [text("only synthetic", true)] }),
  h.previewTextFromMessage({ info: { id: "m" }, parts: [text("   ")] }),
  h.previewTextFromMessage({ info: { id: "m" }, parts: [text("y".repeat(141))] }),
];

console.log(
  JSON.stringify({
    unavailable,
    workspaceNotice: h.formatWorkspaceRewindNoticeBody({
      checkpoint,
      evaluation: { strategy: "active_chain" },
      restoredFiles,
      rewindId: "rewind_x",
    }),
    forkNotice: h.formatWorkspaceForkNoticeBody({ checkpoint, parentSessionId: "ses_p", restoredFiles }),
    forkAtMessageNotice: h.formatWorkspaceForkAtMessageNoticeBody({
      parentSessionId: "ses_p",
      restoredFiles,
      targetMessageId: "msg_3",
      undoneCheckpointCount: 2,
    }),
    conversationForkNotice: h.formatConversationForkNoticeBody({
      parentSessionId: "ses_p",
      targetMessageId: "msg_3",
    }),
    conversationNotice: h.formatConversationRewindNoticeBody({
      keptMessageCount: 4,
      preview: "hi there",
      rewindId: "rewind_x",
      targetMessageId: "msg_3",
    }),
    conversationNoticeNoPreview: h.formatConversationRewindNoticeBody({
      keptMessageCount: 0,
      rewindId: "rewind_x",
      targetMessageId: "msg_3",
    }),
    selectLatest: h.selectCheckpointForRewind(events)?.checkpointId ?? null,
    selectById: h.selectCheckpointForRewind(events, "cp_1")?.checkpointId ?? null,
    selectMissing: h.selectCheckpointForRewind(events, "cp_2")?.checkpointId ?? null,
    evaluationItems: h.buildRewindEvaluationItems(events),
    preview,
  }),
);
