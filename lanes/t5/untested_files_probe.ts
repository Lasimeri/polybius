// Twenty-second run of lane t5: pins the expected values of the tests of
// dynamic_workflow_run_progress.rs and workspace_generate_text.rs. Builds the original's runtime
// with the original's own test fixture (createTestAgentRuntime over the in-memory event store,
// no session store, no ports) and prints one "label<TAB>json" per line.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/untested_files_probe.ts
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
const build = () =>
  createTestAgentRuntime(createSessionId(SESSION), { workingDirectory: "/work/probe" }, {
    eventStore: createTestSessionEventStore(),
  }) as Record<string, any>;

// workspace_generate_text: the input check before any model is built
for (const [label, input] of [
  ["blank_prompt", { selection: { providerId: "test", modelId: "m" }, prompt: "  \n", querySource: "" }],
  ["empty_messages", { selection: { providerId: "test", modelId: "m" }, messages: [], querySource: "" }],
] as const) {
  const r = build();
  try {
    await r.generateWorkspaceText(input);
    out(`workspace_generate_text.${label}`, "resolved");
  } catch (error) {
    out(`workspace_generate_text.${label}`, (error as Error).message);
  }
}

// dynamic_workflow_run_progress: one event on the parent session, root trace, no turn
{
  const r = build();
  const store = r.getSessionEventStore();
  const before = (await store.getEvents(r.getSessionId())).length;
  await r.recordDynamicWorkflowRunProgress({
    runId: "run-1",
    sequence: 3,
    eventType: "node-started",
    payload: { nodeId: "n1" },
  });
  // run-stalled without sinceMs: the event lands, the notification is skipped
  await r.recordDynamicWorkflowRunProgress({
    runId: "run-1",
    sequence: 4,
    eventType: "run-stalled",
    payload: { reason: "x" },
  });
  const events = (await store.getEvents(r.getSessionId())).slice(before);
  out("progress.count", events.length);
  out("progress.types", events.map((e: { type: string }) => e.type));
  out("progress.payloads", events.map((e: { payload: unknown }) => e.payload));
  out("progress.turn_ids", events.map((e: { turnId?: string }) => e.turnId ?? null));
  out("progress.trace_is_root", events.map((e: { traceId: string }) => e.traceId === r.rootTraceContext.traceId));
  out("progress.notification_queue", r.backgroundTaskNotificationQueue?.length ?? "<none>");
}
