// Lane t5 run 23, R-T18-8: the request after a reopen on the original's own runtime fixture
// (createTestAgentRuntime over the in-memory event store and the original's recording session
// store, as lanes/t11/turn_e2e_probe.ts). Runtime one runs "First prompt."; a second runtime on
// the same store resumes (resumeFromStore) and runs "Second prompt.". Printed: every non-system
// message of each request as "role: text" (text blocks joined by " | "), first 60 characters.
// Run: HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/reopen_fixture_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t5/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createTestModelFactory } = await import(`${B}/core/tests/test-runtime-model.ts`);
const { createRecordingSubagentSessionStore } = await import(`${B}/core/tests/subagent-test-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);

const SESSION = "00000000-0000-4000-8000-000000000001";
const store = createRecordingSubagentSessionStore() as Record<string, any>;
const requests: string[][] = [];
const make = (answer: string) =>
  createTestAgentRuntime(
    createSessionId(SESSION),
    { workingDirectory: "/work/probe", titleGeneration: { enabled: false }, modelStreaming: "on" },
    {
      eventStore: createTestSessionEventStore(),
      sessionStore: store,
      modelFactory: createTestModelFactory({
        async *streamText(request: any) {
          requests.push(
            (request.messages as any[])
              .filter((m) => m.role !== "system")
              .map((m) => {
                const text =
                  typeof m.content === "string"
                    ? m.content
                    : (m.content ?? []).map((b: any) => b.text ?? "").join(" | ");
                return `${m.role}: ${text}`.slice(0, 60);
              }),
          );
          yield { type: "text_start", id: "txt" };
          yield { type: "text_delta", id: "txt", text: answer };
          yield { type: "text_end", id: "txt" };
          yield { type: "finish", finishReason: "stop", usage: { inputTokens: 11, outputTokens: 5 } };
        },
      }),
    },
  ) as Record<string, any>;
const one = make("First answer.");
await one.executeTurn("First prompt.");
const two = make("Second answer.");
await two.resumeFromStore();
await two.executeTurn("Second prompt.");
for (const [index, rows] of requests.entries()) {
  console.log(`request ${index + 1}`);
  for (const row of rows) console.log(`  ${JSON.stringify(row)}`);
}
process.exit(0);
