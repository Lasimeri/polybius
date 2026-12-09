// Prints what the original answers for the values pinned in part 2 of lane t5 (fourth run):
// methods/dynamic_workflow_activation.rs, projection_anchor.rs, input_intent_persistence.rs.
// Run from lanes/t5/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t5/part2_probe.ts
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const M = `${SRC}/runtime/methods`;

const out = (section: string, value: unknown) => console.log(`${section}\t${JSON.stringify(value)}`);

// activation
{
  const dwa = await import(`${M}/dynamic-workflow-activation.ts`);
  out("activation default", dwa.resolveInitialDynamicWorkflowToolsActivated({}));
  out("activation onDemand", dwa.resolveInitialDynamicWorkflowToolsActivated({ dynamicWorkflowToolsOnDemand: true }));
  out("activation off", dwa.resolveInitialDynamicWorkflowToolsActivated({ dynamicWorkflowToolsOnDemand: false }));
  const entry = dwa.buildDynamicWorkflowActivationEntry("ses_probe", "resume_history");
  out("activation entry same times", entry.time.created === entry.time.updated);
  out("activation entry", { ...entry, time: { created: 0, updated: 0 } });
  const user = (text: string) => ({ info: { role: "user" }, parts: [{ type: "text", text }] });
  for (const text of ["/workflow", "/WORKFLOW run", "/workflow\tx", "/workflows", " /workflow", "workflow", "  /workflow  "]) {
    out(`activation pattern ${JSON.stringify(text)}`, dwa.persistedMessagesShowDynamicWorkflow([user(text)]));
  }
}

// anchor
{
  const pa = await import(`${M}/projection-anchor.ts`);
  const trace = (turnId?: string) => ({ traceId: "trace_probe", spanId: "span_probe", ...(turnId === undefined ? {} : { turnId }) });
  out("anchor none", pa.buildProjectionAnchor(trace()) ?? null);
  out("anchor turn", pa.buildProjectionAnchor(trace("turn_1")));
  out("anchor all", pa.buildProjectionAnchor(trace("turn_1"), "realUser", "cmd_1"));
  out("anchor empty command", pa.buildProjectionAnchor(trace(), undefined, ""));
  out("anchor empty turn", pa.buildProjectionAnchor(trace("")));
  for (const source of ["background_task", "subagent", "goal-continuation", "rewind", "workflow_launch"]) {
    out(`anchor origin ${source}`, pa.mapSyntheticSourceToAnchorOrigin(source));
  }
}

// notice
{
  const sn = await import(`${M}/synthetic-notice-metadata.ts`);
  const { SYNTHETIC_USER_MESSAGE_SOURCES } = await import(
    "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts"
  );
  const lines: string[] = [];
  for (const source of SYNTHETIC_USER_MESSAGE_SOURCES) {
    for (const visibility of ["model-only", "user-visible"]) {
      lines.push(JSON.stringify(sn.buildSyntheticUserNoticeSemantics(source, visibility)));
    }
  }
  out("notice semantics", lines.join("\n"));
  const caller = { visibility: "x", a: 1, runtimeMessage: { k: 1 }, b: 2 };
  out("notice message none", sn.buildSyntheticUserNoticeMessageMetadata("fork", "model-only", undefined));
  out("notice message caller", sn.buildSyntheticUserNoticeMessageMetadata("fork", "model-only", caller));
  out("notice part caller", sn.buildSyntheticUserNoticePartMetadata("fork", "model-only", caller));
  for (const source of SYNTHETIC_USER_MESSAGE_SOURCES) {
    out(`notice part ${source}`, sn.buildSyntheticUserNoticePartMetadata(source, "user-visible", undefined));
  }
}

// history entries
{
  const ch = await import(`${M}/context-history-entries.ts`);
  const entries = ch.buildContextHistoryEntries({
    sections: [], totalChars: 0, totalTokens: 0,
    systemMessages: [{ role: "system", content: "first" }, { role: "system", content: "second" }],
    metaUserAttachments: [
      { source: "context_prefix", content: "prefix body" },
      { source: "skills_listing", content: "skills body" },
    ],
  });
  out("history entries", entries);
}

// mcp
{
  const mcp = await import(`${M}/mcp.ts`);
  const servers = {
    cua: {
      type: "stdio", command: "x",
      env: { ZCODE_PLUGIN_ID: " computer-use@zcode-plugins-official ", ZCODE_CUA_PLUGIN_AUTHORITY: "secret" },
    },
  };
  out("mcp official without authority", [...mcp.computeOfficialCuaServerNames(servers, new Set(["cua"]))]);
}

// bash snapshot
{
  const bs = await import(`${M}/bash-shell-snapshot.ts`);
  const trace = { traceId: "trace_probe" };
  const values = [
    { dialect: "posix", source: "user-config", display: { name: "bash", x: 1 }, path: "/p", id: 7, label: "L" },
    { dialect: "legacy-shell", source: "legacy-fallback", display: { name: "sh" } },
    { dialect: "fish", source: "user-config", display: { name: "f" } },
    { dialect: "posix", source: "env", display: { name: "f" } },
    { dialect: "posix", source: "user-config", display: { name: 1 } },
    { dialect: "posix", source: "user-config", display: [] },
    [],
    "posix",
  ];
  for (const data of values) {
    const store = { sessionEntries: async () => [{ data }] };
    const restore = await bs.readPersistedBashShellSelectionSnapshot({ sessionId: "s", sessionStore: store, traceContext: trace });
    out(`bash snapshot parse ${JSON.stringify(data)}`, restore);
  }
  out("bash snapshot no store", await bs.readPersistedBashShellSelectionSnapshot({ sessionId: "s", sessionStore: undefined, traceContext: trace }));
  out("bash snapshot empty", await bs.readPersistedBashShellSelectionSnapshot({ sessionId: "s", sessionStore: { sessionEntries: async () => [] }, traceContext: trace }));
  const usable = { dialect: "posix", source: "user-config", display: { name: "ok" }, path: process.execPath };
  const stale = { dialect: "posix", source: "user-config", display: { name: "gone" }, path: `${process.execPath}.missing` };
  const current = { dialect: "posix", source: "auto-detected", display: { name: "now" } };
  const resolve = (selection: unknown, currentSelection: unknown) =>
    bs.resolveBashShellSnapshotForResume({ currentSelection, restore: { status: "restored", selection }, traceContext: trace });
  out("bash snapshot usable", resolve(usable, current).status);
  out("bash snapshot fallback", resolve(stale, current));
  out("bash snapshot stale", resolve(stale, undefined));
  const usableCases = [
    { dialect: "legacy-shell", source: "legacy-fallback", display: { name: "s" } },
    { dialect: "legacy-shell", source: "legacy-fallback", display: { name: "s" }, path: "  " },
    { dialect: "legacy-shell", source: "legacy-fallback", display: { name: "s" }, path: "x" },
    { dialect: "posix", source: "user-config", display: { name: "s" } },
    { dialect: "cmd", source: "auto-detected", display: { name: "c" }, path: "CMD.EXE" },
    { dialect: "cmd", source: "auto-detected", display: { name: "c" }, path: "C:\\cmd.exe" },
  ];
  for (const selection of usableCases) {
    out(`bash snapshot usable ${JSON.stringify(selection)}`, resolve(selection, undefined).status === "restored");
  }
}

// shell environment
{
  const se = await import(`${M}/shell-environment.ts`);
  const gitBash = { dialect: "git-bash", source: "auto-detected", display: { name: "Git Bash (auto)" } };
  const posix = { dialect: "posix", source: "user-config", display: { name: " zsh " } };
  const cases: Array<[string | undefined, string, unknown]> = [
    ["bash", "missing", undefined],
    ["bash", "restored", posix],
    ["bash", "missing", gitBash],
    ["bash", "fallback", posix],
    ["zsh", "fallback", posix],
    ["  ", "missing", posix],
    [undefined, "stale", posix],
  ];
  for (const [persistedShell, restoreStatus, selection] of cases) {
    out(`shell environment kind ${JSON.stringify([persistedShell ?? null, restoreStatus, selection !== undefined])}`,
      se.getShellEnvironmentResumeNoticeKind({ persistedShell, restoreStatus, selection }) ?? null);
  }
  out("shell environment notice git", se.buildShellEnvironmentResumeNotice("windows_git_bash_auto_migration", gitBash));
  out("shell environment notice display", se.buildShellEnvironmentResumeNotice("display_change", posix));
}

// session type
{
  const st = await import(`${M}/model-request-session-type.ts`);
  const { SESSION_TASK_TYPES } = await import(
    "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts"
  );
  const rows = [undefined, ...SESSION_TASK_TYPES].map((taskType) =>
    `${taskType ?? "undefined"}=${JSON.stringify(st.resolveModelRequestSessionTypeFromTaskType(taskType))},${JSON.stringify(st.resolveModelRetryBudgetFromTaskType(taskType))}`);
  out("session type", rows.join(" "));
}

// rapid refill
{
  const tl = await import(`${M}/turn-loop-state.ts`);
  const trackings = [undefined, [0, 0], [1, 2], [2, 1], [5, 3], [2, 4]].map((t) =>
    t === undefined ? undefined : { consecutiveRapidRefills: t[0], toolTurnsSinceCompact: t[1] });
  for (const tracking of trackings) out(`rapid refill ${JSON.stringify(tracking ?? null)}`, tl.evaluateRapidRefill(tracking));
  out("rapid refill off peak names", tl.OFF_PEAK_MUTATION_TOOL_NAMES);
  out("rapid refill automation names", tl.AUTOMATION_MUTATION_TOOL_NAMES);
}

// tool search hydration
{
  const th = await import(`${SRC}/agent/tool-search-hydration.ts`);
  out("tool search hydration content x", th.hydrateToolSearchContent("x") ?? null);
  out("tool search hydration announcement 7", th.hydrateToolSearchAnnouncement(7) ?? null);
  out("tool search hydration compact {}", th.hydrateCompactDiscovery({}) ?? null);
  out("tool search hydration announcement", th.hydrateToolSearchAnnouncement({ added: ["A"], removed: [], unchanged: ["B"] }) ?? null);
  out("tool search hydration announcement valid", th.hydrateToolSearchAnnouncement({ addedNames: ["A", "B"], removedNames: ["C"], readdedNames: ["B"] }) ?? null);
  out("tool search hydration announcement refine", th.hydrateToolSearchAnnouncement({ addedNames: ["A"], removedNames: [], readdedNames: ["B"] }) ?? null);
}

// intent
{
  const ip = await import(`${M}/input-intent-persistence.ts`);
  const minimal = {
    sourceCommandId: "cmd_1", queueItemId: "q_1", clientId: "client_1", kind: "sendText",
    admissionSeq: 3, admittedAt: 1000, requestedDelivery: "queue", admittedDelivery: "queue",
  };
  out("intent none", ip.buildPersistedConversationInputIntent("hi", undefined, "queued") ?? null);
  out("intent minimal queued", ip.buildPersistedConversationInputIntent("hi", minimal, "queued"));
  out("intent minimal drained", ip.buildPersistedConversationInputIntent("hi", minimal, "drained"));
  const guided = {
    sourceCommandId: "cmd_2", queueItemId: "q_2", clientId: "client_2", kind: "sendText",
    text: "canonical", admissionSeq: 4, admittedAt: 2000, requestedDelivery: "guide",
    admittedDelivery: "guide", queuePosition: 0, planEnabled: false, attachmentRefs: [],
  };
  out("intent guided queued", ip.buildPersistedConversationInputIntent("shown", guided, "queued"));
  out("intent guided drained", ip.buildPersistedConversationInputIntent("shown", guided, "drained"));
  const fellBack = {
    sourceCommandId: "cmd_3", queueItemId: "q_3", clientId: "client_3", kind: "sendText",
    admissionSeq: 5, admittedAt: 3000, requestedDelivery: "guide", admittedDelivery: "queue",
    fallbackReasonCode: "turn_not_steerable",
  };
  out("intent fell back", ip.buildPersistedConversationInputIntent("x", fellBack, "queued"));
}
