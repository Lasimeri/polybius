// Lane t18 run 8 item 4: the role and position of the hook context, the agent listing and the
// skills reminder in the original's first request, once with the model property
// `supportsMidConversationSystem: false` (the value of the original's catch-all model rule
// `.*` in config/provider/zcode-builtin.json, so what a personal provider's model gets unless a
// rule says otherwise) and once with `true` (what path B's model rule set until run 8).
// The runtime is the original's test fixture with an in-memory hook runner (one
// UserPromptSubmit hook returning added context) and a skill port with one skill.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/message_roles_probe.ts
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const { createTestAgentRuntime } = await import(`${R}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${R}/core/tests/test-event-store.ts`);
const { createTestModelFactory } = await import(`${R}/core/tests/test-runtime-model.ts`);
const { createInMemoryHookRunner } = await import(`${R}/core/src/hooks/index.ts`);
const c = await import(`${R}/core/node_modules/@zcode/contracts/src/index.ts`);

// Every marker a message holds (a message may hold several), else its first 60 characters.
const label = (text: string) => {
  const found: string[] = [];
  if (text.includes("HOOK-CONTEXT")) found.push("hook context");
  if (text.includes("Available agent types")) found.push("agent listing");
  if (text.includes("alpha description")) found.push("skills reminder");
  if (text.includes("The prompt.")) found.push("prompt");
  return found.length > 0 ? found.join(" + ") : `other: ${JSON.stringify(text.slice(0, 60))}`;
};

for (const mid of [false, true]) {
  const sessionId = c.createSessionId(`roles-${mid}`);
  const hookRunner = createInMemoryHookRunner({});
  hookRunner.register({
    event: c.HookEventName.UserPromptSubmit,
    callback: async () => ({
      hookSpecificOutput: {
        additionalContext: "HOOK-CONTEXT",
        hookEventName: c.HookEventName.UserPromptSubmit,
      },
    }),
  });
  const skillPort = {
    async discoverSkills() {
      return {
        skills: [
          {
            name: "alpha",
            description: "alpha description",
            path: "/workspace/.zcode/skills/alpha/SKILL.md",
            directory: "/workspace/.zcode/skills/alpha",
            rootPath: "/workspace/.zcode/skills",
            scope: "project",
            source: "zcode",
            safeToAutoLoad: true,
            frontmatterKeys: ["name", "description"],
          },
        ],
        diagnostics: [],
        totalDiscovered: 1,
      };
    },
    async loadSkill() {
      throw new Error("not needed");
    },
  };
  let n = 0;
  const runtime = createTestAgentRuntime(sessionId, { workingDirectory: "/workspace" }, {
    eventStore: createTestSessionEventStore(),
    hookRunner,
    skillPort,
    modelFactory: createTestModelFactory({
      properties: { supportsMidConversationSystem: mid },
      async generateText(request: { messages: Array<{ role: string; content: unknown }> }) {
        n += 1;
        if (n === 1) {
          console.log(`supportsMidConversationSystem=${mid}: ${request.messages.length} messages`);
          request.messages.forEach((m, i) => {
            const text = String(c.modelMessageContentToText(m.content as never));
            console.log(`  [${i}] ${m.role}: ${label(text)}`);
          });
        }
        return {
          finishReason: "stop",
          text: "Answer.",
          usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 },
          content: [{ type: "text", text: "Answer." }],
        };
      },
    } as never),
  });
  await runtime.executeTurn("The prompt.");
}
process.exit(0);
