// Probe (lane t13, third run): runs the original's persistStableForkCompletionBoundary,
// stableForkHistoryMessages, selectionSideChatHistoryMessages, createForkIdentityMap,
// previewWorkspaceFileRewind, hashContent (sha256 hex) and compareByPath (localeCompare) over
// in-memory doubles. No file, network or store is touched.
// Run from lanes/t13/scratch: HOME=$PWD ../../../x js <absolute path of this file>
import { createHash } from "node:crypto";
const core = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const sfb = await import(`${core}/runtime/methods/stable-fork-boundary.ts`);
const sf = await import(`${core}/runtime/methods/session-fork.ts`);
const fr = await import(`${core}/runtime/methods/file-rewind.ts`);

const SID = "ses_probe";
const user = (id: string, anchor?: object) => ({
  info: { id, sessionID: SID, role: "user", time: { created: 1 }, agent: "a", ...(anchor ? { anchor } : {}) },
  parts: [],
});
const assistant = (id: string, completed: boolean, anchor?: object, error?: object) => ({
  info: {
    id, sessionID: SID, role: "assistant", time: completed ? { created: 2, completed: 3 } : { created: 2 },
    parentID: "u", mode: "build", agent: "a", path: { cwd: "/w", root: "/w" }, cost: 0,
    tokens: { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } },
    ...(anchor ? { anchor } : {}), ...(error ? { error } : {}),
  },
  parts: [],
});
const out: Record<string, unknown> = {};

// 1. persistStableForkCompletionBoundary
async function boundary(messages: any[], input: any) {
  const saved: any[] = [];
  const runtime: any = {
    sessionId: SID,
    sessionStore: { messages: async () => messages, saveMessage: async (m: any) => saved.push(m) },
  };
  await sfb.persistStableForkCompletionBoundary(runtime, input);
  return saved.map((m) => m.anchor);
}
const msgs = [user("u1"), assistant("a1", true), user("u2"), assistant("a2", true, { sourceCommandId: "c1" })];
const trace = { traceId: "trace-1", turnId: "turn-1" };
out.boundaryOk = await boundary(msgs, { boundaryMessageId: "a2", startMessageId: "u2", historyRoundCount: 2, traceContext: trace });
out.boundaryIncomplete = await boundary([user("u1"), assistant("a1", false)], { boundaryMessageId: "a1", startMessageId: "u1", historyRoundCount: 1, traceContext: trace });
out.boundaryNoStart = await boundary(msgs, { boundaryMessageId: "a2", startMessageId: "zz", historyRoundCount: 1, traceContext: trace });

// 2. stableForkHistoryMessages
const hist = (target: any, list: any[] = msgs) => {
  try { return sf.stableForkHistoryMessages(list, target).map((m: any) => m.info.id); }
  catch (e: any) { return `error: ${e.message}`; }
};
const t = (ids: string[], b: string) => ({ productTurnId: "p", transcriptTurnId: "t", orderedMessageIds: ids, boundaryMessageId: b });
out.histOk = hist(t(["u2", "a2"], "a2"));
out.histEmpty = hist(t([], "a2"));
out.histBadBoundary = hist(t(["u2", "a2"], "u2"));
out.histDuplicate = hist(t(["a2", "a2"], "a2"));
out.histMissing = hist(t(["zz", "a2"], "a2"));
out.histGap = hist(t(["u1", "a2"], "a2"));
out.histUserBoundary = hist(t(["a1", "u2"], "u2"));
out.histErrorBoundary = hist(t(["u2", "a3"], "a3"), [...msgs.slice(0, 3), assistant("a3", true, undefined, { name: "X", data: {} })]);

// 3. selectionSideChatHistoryMessages
const side = [user("u1", { turnId: "T1", origin: "realUser" }), assistant("a1", true, { turnId: "T1" }),
  user("u2", { turnId: "T2", origin: "realUser" }), assistant("a2", false, { turnId: "T2" }),
  assistant("a3", false, { turnId: "T3" })];
out.sideNone = sf.selectionSideChatHistoryMessages(side).map((m: any) => m.info.id);
out.sideT2 = sf.selectionSideChatHistoryMessages(side, "T2").map((m: any) => m.info.id);
out.sideT3 = sf.selectionSideChatHistoryMessages(side, "T3").map((m: any) => m.info.id);
out.sideT9 = sf.selectionSideChatHistoryMessages(side, "T9").map((m: any) => m.info.id);

// 4. createForkIdentityMap: key sets and value prefixes
const idMsgs = [
  user("u1", { turnId: "T1", productTurnId: "u1" }),
  { ...assistant("a1", true, { turnId: "T1", productTurnId: "P9" }), parts: [
    { id: "p1", sessionID: SID, messageID: "a1", type: "text", text: "x" },
    { id: "p2", sessionID: SID, messageID: "a1", type: "tool", callID: "call1", tool: "Read",
      state: { status: "completed", input: {}, output: "", title: "", metadata: {}, time: { start: 1, end: 2 },
        attachments: [{ id: "att1", sessionID: SID, messageID: "a1", type: "file", mime: "text/plain", url: "u" }] } },
    { id: "p3", sessionID: SID, messageID: "a1", type: "timeline", timelineType: "goal_verification",
      anchorTurnId: "T2", targetId: "tg1", verificationId: "v1" },
  ] },
];
const entries = [{ id: "e1", sessionID: SID, type: "x", time: { created: 1, updated: 1 },
  data: { payload: { verificationId: "v2", anchorTurnId: "T3" } } }];
const map = sf.createForkIdentityMap({ childSessionId: "ses_child", entries, goalSnapshots: [{ targetID: "tg2" }],
  messages: idMsgs, parentSessionId: SID });
const keys = (m: Map<string, string>) => [...m.keys()].sort();
out.identityKeys = {
  messageIds: keys(map.messageIds), partIds: keys(map.partIds), turnIds: keys(map.turnIds),
  productTurnIds: keys(map.productTurnIds), targetIds: keys(map.targetIds),
  verifierEntryIds: keys(map.verifierEntryIds), verificationIds: keys(map.verificationIds),
  toolCallIds: keys(map.toolCallIds),
};
out.identityProductU1IsMessageId = map.productTurnIds.get("u1") === map.messageIds.get("u1");
out.identityNoticeProductIsHidden = map.notice.productTurnId === map.notice.hiddenMessageId;
out.identityPrefixes = [map.targetIds.get("tg1").slice(0, 12), map.verificationIds.get("v1").slice(0, 12),
  map.verifierEntryIds.get("e1").slice(0, 17)];

// 5. previewWorkspaceFileRewind over doubles
const files: Record<string, string> = { "/w/a.txt": "after-a", "/w/b.txt": "changed-b" };
const artifacts: Record<string, string> = {
  "art://1": JSON.stringify({ version: 1, kind: "workspace_file_before_change", createdAt: "2026-01-01T00:00:00.000Z",
    toolCallId: "c1", toolName: "Write", files: [
      { path: "a.txt", existedBefore: true, beforeContent: "before-a", afterContent: "after-a", structuredPatch: [] },
      { path: "/w/b.txt", existedBefore: false, beforeContent: null, afterContent: "after-b", structuredPatch: [] },
      { path: "c.txt", existedBefore: false, beforeContent: null, structuredPatch: [] },
    ] }),
  "art://2": JSON.stringify({ version: 1, kind: "workspace_file_before_change", createdAt: "2026-01-01T00:00:00.000Z",
    toolCallId: "c2", toolName: "Bash", files: [
      { path: "z.txt", existedBefore: true, beforeContent: "q", afterContent: "r", structuredPatch: [] },
    ] }),
};
const checkpointEvent = (n: number, msg: string) => ({
  id: `ev${n}`, sessionId: SID, turnId: "T1", type: "checkpoint_created", timestamp: n, traceId: "t", sequenceNumber: n,
  payload: { checkpointId: `cp${n}`, messageId: msg, scope: "workspace", snapshotRef: `art://${n}`, fileCount: 1 },
});
const notFound = Object.assign(new Error("missing"), { name: "FileSystemPortError", code: "not_found" });
const fsPort = {
  readTextFile: async ({ path }: any) => {
    if (!(path in files)) throw notFound;
    return { path, content: files[path], encoding: "utf8", bytesRead: 1, sizeBytes: 1, truncated: false };
  },
};
const rt: any = {
  sessionId: SID, workspaceRoot: "/w", rootTraceContext: trace, fileSystemPort: fsPort,
  artifactStore: { readToolResultArtifact: async ({ uri }: any) => ({ content: artifacts[uri] }) },
  eventStore: { getEvents: async () => [checkpointEvent(1, "m1"), checkpointEvent(2, "m1")] },
};
out.previewByMessage = await fr.previewWorkspaceFileRewind.call(rt, { targetMessageId: "m1" });
out.previewByTurn = await fr.previewWorkspaceFileRewind.call(rt, { targetTurnId: "T1" });
out.previewSplitTurn = await fr.previewWorkspaceFileRewind.call(rt, { targetTurnId: "T1~q2" });
out.previewNoStore = await fr.previewWorkspaceFileRewind.call({ ...rt, artifactStore: undefined }, {});
out.previewNoFs = await fr.previewWorkspaceFileRewind.call({ ...rt, fileSystemPort: undefined }, {});

// 6. hashContent and compareByPath
out.sha = ["", "abc", "x".repeat(55), "x".repeat(56), "x".repeat(64), String.fromCharCode(0xe9, 0x74, 0xe9)].map((s) =>
  createHash("sha256").update(s).digest("hex"));
out.sorted = ["b.txt", "B.txt", "a_b", "a-b", "a.b", "a/b", "a1", "A1", "a", "_x", "~x", "$x", "10", "9"]
  .sort((l, r) => l.localeCompare(r));

console.log(JSON.stringify(out, null, 1));
