// Seventeenth run of lane t5: pins `resume::runtime_tests::the_target_state_becomes_one_attachment`.
// The original's injectTargetStateIntoMessageHistory over its own runtime fixture: once with no
// goal (nothing added) and once with a goal; prints the message count and the last runtime entry.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/inject_target_state_probe.ts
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
const { injectTargetStateIntoMessageHistory } = await import(
  `${B}/core/src/runtime/methods/resume.ts`
);

const SESSION = "00000000-0000-4000-8000-000000000001";
const runtime = createTestAgentRuntime(createSessionId(SESSION), { workingDirectory: "/work/probe" }, {
  eventStore: createTestSessionEventStore(),
}) as Record<string, any>;
const count = () => runtime.messageHistory.getMessageCount();
console.log("count.start", count());
injectTargetStateIntoMessageHistory.call(runtime, null);
console.log("count.null", count());
const goal = {
  targetId: "target_1",
  sessionId: createSessionId(SESSION),
  objective: "Ship the probe",
  status: "active",
  tokenBudget: 50000,
  tokensUsed: 1200,
  timeUsedSeconds: 90,
  time: { created: 1700000000000, updated: 1700000000000 },
};
injectTargetStateIntoMessageHistory.call(runtime, goal);
console.log("count.goal", count());
const entries = runtime.messageHistory.toRuntimeEntries();
console.log("goal.json", JSON.stringify(goal));
console.log("last", JSON.stringify(entries[entries.length - 1]));
