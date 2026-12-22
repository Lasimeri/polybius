// Twenty-second run of lane t5: pins the expected values of the method-table test
// (methods/index.rs `tests`), which calls a handful of methods through the two traits on a
// constructed runtime. Builds the original's runtime with the original's own test fixture
// (createTestAgentRuntime over the in-memory event store, no session store, no ports) and
// prints one "label<TAB>json" per line.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/method_table_probe.ts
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

{
  const r = build();
  out("table.get_mode", r.getMode());
  out("table.get_plan_enabled", r.getPlanEnabled());
  r.updateConfig({ planEnabled: true });
  out("table.update_config.plan.mode", r.getMode());
  out("table.update_config.plan.plan_enabled", r.getPlanEnabled());
  out("table.update_config.plan.needs_exit_reminder", r.needsPlanModeExitReminder);
  r.updateConfig({ planEnabled: false });
  out("table.update_config.unplan.plan_enabled", r.getPlanEnabled());
  out("table.update_config.unplan.needs_exit_reminder", r.needsPlanModeExitReminder);
  r.updateConfig({ mode: "auto" });
  out("table.update_config.auto.mode", r.getMode());
  out("table.get_pending_permission_requests", r.getPendingPermissionRequests());
  out("table.get_session_id", String(r.getSessionId()));
  out("table.get_active_turn_info", r.getActiveTurnInfo());
  out("table.load_checkpoint_message_previews", [...(await r.loadCheckpointMessagePreviews())]);
  out("table.list_workspace_checkpoints", await r.listWorkspaceCheckpoints({ limit: 2 }));
  await r.drainMemoryExtractions();
  out("table.drain_memory_extractions", "returned");
  out(
    "table.start_target_turn_accounting.null",
    await r.startTargetTurnAccounting({
      inputID: "input-1",
      startedAtMs: 0,
      startedTarget: null,
      traceContext: { traceId: "trace-1" },
    }),
  );
}
