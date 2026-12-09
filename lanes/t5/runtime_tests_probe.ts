// Tenth run of lane t5: pins the expected values of the tests over the runtime that wait on
// AgentRuntime::new. Builds the original's runtime with the original's own test fixture
// (createTestAgentRuntime over the in-memory event store, no session store, no ports), calls
// one runtime function per row and prints the state it leaves, one "label<TAB>json" per line.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/runtime_tests_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t5/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);

const SESSION = "00000000-0000-4000-8000-000000000001";
const out = (label: string, value: unknown) =>
  console.log(`${label}\t${JSON.stringify(value === undefined ? "<undefined>" : value)}`);
const build = (config: Record<string, unknown> = {}) =>
  createTestAgentRuntime(createSessionId(SESSION), { workingDirectory: "/work/probe", ...config }, {
    eventStore: createTestSessionEventStore(),
  }) as Record<string, any>;

// the fixture's model (the Rust fixture builds the same one)
{
  const { createTestModelFactory } = await import(`${B}/core/tests/test-runtime-model.ts`);
  const m = createTestModelFactory({})({
    selection: { providerId: "test", modelId: "default-runtime-model" },
  });
  out("model.ids", [String(m.providerId), String(m.modelId)]);
  out("model.properties", m.properties);
  out("model.option_specs", m.optionSpecs);
  out("model.options", m.options);
}

// config.rs on_runtime
{
  const r = build();
  out("config.get_mode.default", r.getMode());
  out("config.get_plan_enabled.default", r.getPlanEnabled());
  out("config.get_session_model_selection.default", r.getSessionModelSelection());
  r.setSessionModelSelection({ providerId: "p", modelId: "m" });
  out("config.get_session_model_selection.set", r.getSessionModelSelection());
  r.setSessionModelSelection(undefined);
  out("config.get_session_model_selection.cleared", r.getSessionModelSelection());
  out("config.get_project_id", r.getProjectId());
  r.setWorkingDirectory("/work/probe/sub");
  out("config.set_working_directory.working", r.workingDirectory);
  out("config.set_working_directory.project_id_unchanged", r.getProjectId());
  out("config.get_active_turn_info.idle", r.getActiveTurnInfo());
  out("config.get_session_id", String(r.getSessionId()));
  out("config.get_tools.names", r.getTools().map((t: { name: string }) => t.name));
  out("config.cached_tools.after_get_tools", r.cachedTools === undefined ? "<undefined>" : r.cachedTools.length);
  r.invalidateToolCache();
  out("config.cached_tools.after_invalidate", r.cachedTools == null ? String(r.cachedTools) : r.cachedTools.length);
  let calls = 0;
  const unsubscribe = r.subscribeEvents({ handleEvent: () => { calls += 1; } });
  out("config.subscribe_events.count", r.eventSinks.size);
  r.subscribeEvents;
  unsubscribe();
  out("config.subscribe_events.after_unsubscribe", r.eventSinks.size);
  const rp = build({ mode: "plan" });
  out("config.get_mode.plan", rp.getMode());
  out("config.get_plan_enabled.plan", rp.getPlanEnabled());
  const rpe = build({ planEnabled: true });
  out("config.get_mode.plan_enabled", rpe.getMode());
  out("config.get_plan_enabled.plan_enabled", rpe.getPlanEnabled());
}

// events.rs
{
  const r = build();
  out("events.is_session_persisted.initial", r.isSessionPersisted());
  const e = r.createEvent("model_network_status", { status: "idle" }, { traceId: "trace-1", turnId: "turn-1" });
  out("events.create_event.keys", Object.keys(e).sort());
  out("events.create_event.trace", [e.traceId, e.turnId, e.sequenceNumber, e.schemaVersion]);
  out("events.create_event.type", e.type);
  out("events.create_event.session", String(e.sessionId));
  out("events.create_event.payload", e.payload);
  out("events.create_event.seq", e.seq);
}

// residency.rs
{
  const r = build();
  out("residency.has.initial", r.hasResidencyBlockingWork());
  let resolve: (v: number) => void = () => {};
  const tracked = r.trackResidencyBlockingWork(new Promise<number>((res) => { resolve = res; }));
  out("residency.has.during", r.hasResidencyBlockingWork());
  out("residency.count.during", r.residencyBlockingWorkCount);
  resolve(7);
  const value = await tracked;
  out("residency.track.value", value);
  out("residency.has.after", r.hasResidencyBlockingWork());
  let failed = "";
  try {
    await r.trackResidencyBlockingWork(Promise.reject(new Error("boom")));
  } catch (error) {
    failed = (error as Error).message;
  }
  out("residency.track.error", failed);
  out("residency.has.after_error", r.hasResidencyBlockingWork());
}

// target.rs
{
  const r = build();
  const target = await import(`${B}/core/src/runtime/methods/target.ts`);
  out("target.exports", Object.keys(target).filter((k) => /Running/.test(k)));
  const fn = target.hasRunningBackgroundTaskForGoalContinuation;
  out("target.has_running_background_task", fn ? await fn.call(r) : "<missing>");
}

// context.rs, background.rs, mcp.rs, background_notifications.rs, timeline_persistence.rs
{
  const M = `${B}/core/src/runtime/methods`;
  const context = await import(`${M}/context.ts`);
  const background = await import(`${M}/background.ts`);
  const mcp = await import(`${M}/mcp.ts`);
  const notifications = await import(`${M}/background-notifications.ts`);
  const timeline = await import(`${M}/timeline-persistence.ts`);
  const workspace = await import(`${M}/workspace-checkpoint-persistence.ts`);
  const r = build();
  out("context.should_stream_model_text.default", context.shouldStreamModelText.call(r));
  out("context.should_stream_model_text.on", context.shouldStreamModelText.call(build({ modelStreaming: "on" })));
  out("context.should_stream_model_text.off", context.shouldStreamModelText.call(build({ modelStreaming: "off" })));
  out("background.has_running_background_tasks", background.hasRunningBackgroundTasks.call(r));
  const before = [r.mcpInitialized, r.mcpToolsRegistered, r.mcpStartupPromise === undefined];
  out("mcp.start.before", before);
  const first = mcp.startMcpStartup.call(r, { traceId: "trace-1" });
  out("mcp.start.first_undefined", first === undefined);
  out("mcp.start.after", [r.mcpInitialized, r.mcpToolsRegistered, r.mcpStartupPromise === undefined]);
  out("mcp.start.second_undefined", mcp.startMcpStartup.call(r, { traceId: "trace-1" }) === undefined);
  notifications.sealBackgroundTaskNotifications.call(r, { reason: "subagent_terminal" });
  out("notifications.seal.not_child", [r.backgroundTaskNotificationsSealed ?? null, r.backgroundTaskNotificationSealReason ?? null]);
  const child = build({ taskType: "subagent_child" });
  notifications.sealBackgroundTaskNotifications.call(child, { reason: "subagent_terminal" });
  out("notifications.seal.child", [child.backgroundTaskNotificationsSealed ?? null, child.backgroundTaskNotificationSealReason ?? null]);
  timeline.recordPendingModelChange.call(r, {
    fromModel: { providerId: "a", modelId: "one" },
    fromModelLabel: "One",
    toModel: { providerId: "b", modelId: "two" },
    toModelLabel: "Two",
  });
  const p1 = r.pendingModelChangeTimeline;
  const brief = (p: Record<string, unknown> | undefined) =>
    p ? { ...p, createdAt: typeof p.createdAt, requestId: String(p.requestId).slice(0, 5) } : null;
  out("timeline.record_pending_model_change", brief(p1));
  timeline.recordPendingModelChange.call(r, {
    toModel: { providerId: "c", modelId: "three" },
    toModelLabel: "Three",
  });
  const p2 = r.pendingModelChangeTimeline;
  out("timeline.record_pending_model_change.second", brief(p2));
  out("timeline.record_pending_model_change.kept", [p2.createdAt === p1.createdAt, p2.requestId === p1.requestId]);
  timeline.recordPendingModelChange.call(r, {
    toModel: { providerId: "a", modelId: "one" },
    toModelLabel: "One again",
  });
  out("timeline.record_pending_model_change.back_to_from", r.pendingModelChangeTimeline ?? null);
  await workspace.restoreWorkspaceCheckpointEntries(r, { traceId: "trace-1" });
  out("workspace.restore_checkpoint_entries.no_store", "resolved");
  await workspace.restoreWorkspaceFileRewindEntries(r, { traceId: "trace-1" });
  out("workspace.restore_file_rewind_entries.no_store", "resolved");
}

// eleventh run: context.rs (ensure_context_initialized, get_skill_catalog,
// create_context_builder_from_snapshot), context_refresh.rs, resume.rs (todos), agent_listing.rs
{
  const M = `${B}/core/src/runtime/methods`;
  const context = await import(`${M}/context.ts`);
  const refresh = await import(`${M}/context-refresh.ts`);
  const resume = await import(`${M}/resume.ts`);
  const listing = await import(`${B}/core/src/runtime/helpers/agent-listing.ts`);
  const trace = { traceId: "trace-1" };
  const kinds = (entries: Record<string, any>[]) =>
    entries.map((e) => `${e.kind}:${e.kind === "attachment" ? e.metadata.source : e.message?.role ?? e.role}`);
  const r = build();
  out("context.ensure.before", [r.contextInitialized, r.contextBuilder === null]);
  await context.ensureContextInitialized.call(r, trace);
  out("context.ensure.after", [r.contextInitialized, r.contextBuilder === null, r.workingDirectory, r.workspaceRoot]);
  out("context.ensure.snapshot", [r.contextSourceSnapshot?.workingDirectory, r.contextSourceSnapshot?.currentDate === undefined]);
  out("context.ensure.memory", [r.memoryRoot ?? null, r.memoryIndexContent ?? null, r.skillLoadOutcome ?? null]);
  out("context.ensure.history_kinds", kinds(r.messageHistory.borrowReadOnlyRuntimeEntries()));
  out("context.ensure.env_info_written", r.config.envInfo?.cwd ?? null);
  out("context.get_skill_catalog", await context.getSkillCatalog.call(r, trace));
  const fresh = build();
  out("context.get_skill_catalog.fresh", await context.getSkillCatalog.call(fresh, trace));
  out("context.get_skill_catalog.fresh_initialized", fresh.contextInitialized);
  const snap = context.createConfigOnlyContextSnapshot.call(build(), "/work/probe");
  const b = build();
  const builder = context.createContextBuilderFromSnapshot.call(b, snap, undefined, { persistEnvInfo: false });
  const built = builder.build();
  out("context.create_builder.sections", built.sections.map((s: { name: string }) => s.name));
  out("context.create_builder.system_count", built.systemMessages.length);
  out("context.create_builder.env_info_not_persisted", b.config.envInfo ?? null);
  const sub = build({ subagentContext: { agentPrompt: "You are a probe." } });
  const subBuilt = context.createContextBuilderFromSnapshot.call(sub, snap).build();
  out("context.create_builder.subagent_sections", subBuilt.sections.map((s: { name: string }) => s.name));
  out("context.create_builder.subagent_env_persisted", sub.config.envInfo?.cwd ?? null);
  const p = build();
  const pre = refresh.rebuildContextPrefix(p, {});
  out("refresh.before_init", [pre.length, p.contextBuilder === null]);
  await context.ensureContextInitialized.call(p, trace);
  const n0 = p.messageHistory.borrowReadOnlyRuntimeEntries().length;
  const post = refresh.rebuildContextPrefix(p, {});
  out("refresh.after_init", [n0, post.length, kinds(post)]);
  out("resume.read_session_todos.no_store", await resume.readSessionTodosForContext.call(build(), trace));
  const l = build();
  out("listing.no_agent_tool", listing.collectRuntimeAgentListing(l, [], [{ name: "Read" }]) ?? null);
  const first = listing.collectRuntimeAgentListing(l, [], [{ name: "Agent" }]);
  out("listing.agent_tool", first ?? null);
  out("listing.agent_tool.delta", [first.metadata.source, first.metadata.agentListingDelta.addedTypes, first.metadata.agentListingDelta.isInitial]);
  out("listing.agent_tool.announced", listing.collectRuntimeAgentListing(l, [first], [{ name: "Agent" }]) ?? null);
}

// eleventh run: the original's recording session store (the Rust fake test_session_store)
{
  const { createRecordingSubagentSessionStore } = await import(`${B}/core/tests/subagent-test-store.ts`);
  const s = createRecordingSubagentSessionStore() as Record<string, any>;
  out("store.read_todos.empty", await s.readTodos({ sessionID: SESSION }));
  await s.updateTodos({ sessionID: SESSION, todos: [{ content: "a", status: "pending", priority: "medium" }] });
  out("store.read_todos.after_update", await s.readTodos({ sessionID: SESSION }));
  const created = await s.createSession({ id: SESSION, projectID: "p", slug: "s", directory: "/work/probe", title: "t", version: "1", time: { created: 5 } });
  out("store.create_session", [created.taskType, created.time]);
  const updated = await s.updateSession({ id: SESSION, title: "u" });
  out("store.update_session", [updated.title, updated.time.created, updated.time.updated > 5]);
  out("store.get_session.missing", await s.getSession("other"));
  let unknown = "";
  try { await s.updateSession({ id: "other", title: "x" }); } catch (e) { unknown = (e as Error).message; }
  out("store.update_session.unknown", unknown);
}

// execution_state.rs, session_mode_port.rs
{
  const R = `${B}/core/src/runtime`;
  const exec = await import(`${R}/execution-state.ts`);
  const modePort = await import(`${R}/session-mode-port.ts`);
  for (const [label, config] of [
    ["default", {}],
    ["plan", { mode: "plan" }],
    ["plan_enabled", { planEnabled: true }],
  ] as const) {
    const r = build(config as Record<string, unknown>);
    out(`execution_state.read.${label}`, exec.readRuntimeExecutionState(r));
    const port = modePort.createRuntimeSessionModePort(r);
    out(`session_mode_port.${label}`, [
      port.getMode(),
      port.isPlanEnabled?.() ?? "<none>",
      port.supportsPermissionFullAccess?.() ?? "<none>",
    ]);
  }
}

// message_persistence.rs
{
  const r = build();
  const projection = await r.rebuildProjection();
  out("message_persistence.rebuild_projection.keys", Object.keys(projection).sort());
  out("message_persistence.rebuild_projection.state", [
    String(projection.id),
    projection.status,
    projection.mode,
    projection.turnCount,
    projection.totalTokenCount,
    projection.contextUsed,
    projection.currentTurnId ?? null,
    projection.activeToolCalls.length ?? Object.keys(projection.activeToolCalls).length,
  ]);
}
