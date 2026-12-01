// What the original does with an Agent call (lane t3, BRIEF-5 part 3, the design's facts): the
// real bootstrap app with a scripted model. Scenario A: a foreground general-purpose agent whose
// child asks for a Bash command (the approval's route and request), then answers; the child's
// request (system prompt head, messages, tools), the parent's tool result text, the events and
// their sessions. Scenario B: Escape (the parent's abort) while the child waits on its model.
// Scenario C: run_in_background: the launch text and the notice the parent model reads later.
// Run: HOME=<scratch> ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/agent_probe.ts
import { mkdirSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createInMemorySessionEventStore } = await import(
  `${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`
);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const dir = `${process.cwd()}/lanes/t3/scratch/agent-probe`;
mkdirSync(dir, { recursive: true });
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const isChild = (messages: Msg[]) =>
  messages.some((m) => m.role === "system" && text(m).includes("You are an agent for ZCode CLI"));
const brief = (messages: Msg[]) => messages.map((m) => `${m.role}:${text(m).slice(0, 70)}`);
const call = (id: string, name: string, input: unknown) => ({
  finishReason: "tool-calls",
  text: "",
  toolCalls: [{ id, name, input }],
  usage,
});
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });

// The CLI's broker (tui-prompt-handler.ts): every runtime's question, the child's included, goes
// to the turn's approval handler; this one records the request and allows.
const permissionBroker = {
  requestPermission: async (request: Record<string, unknown>) => {
    out("permission.keys", Object.keys(request).sort());
    out("permission.toolName", request.toolName);
    out("permission.sessionId.isChild", typeof request.sessionId === "string" && request.sessionId.includes("agent"));
    out("permission.origin", request.origin);
    return { decision: "allow", resolvedAt: new Date() };
  },
};

async function app(name: string, generate: (request: { messages: Msg[]; tools?: Array<{ name: string }>; abortSignal?: AbortSignal }) => Promise<unknown>) {
  return await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker,
    eventStore: createInMemorySessionEventStore(),
    modelExecutor: { generateText: generate } as never,
    runtimeConfig: { workingDirectory: dir },
    sessionId: createSessionId(name),
  });
}

// ---- A: foreground, the child asks for Bash, then answers ----
{
  let parentCalls = 0;
  let childCalls = 0;
  const a = await app("agent-probe-a", async (request) => {
    if (isChild(request.messages)) {
      childCalls++;
      if (childCalls === 1) {
        out("A.child.tools", (request.tools ?? []).map((tool) => tool.name));
        const system = request.messages.filter((m) => m.role === "system").map((m) => text(m));
        out("A.child.system.count", system.length);
        out("A.child.system.heads", system.map((s) => s.slice(0, 120)));
        out("A.child.messages", brief(request.messages.filter((m) => m.role !== "system")));
        out("A.child.lastUser", text(request.messages[request.messages.length - 1]!));
        return call("child_1", "Bash", { command: "touch made-by-child" });
      }
      out("A.child.second.tail", brief(request.messages.slice(-2)));
      return answer("The child made one file.");
    }
    parentCalls++;
    if (parentCalls === 1) {
      out("A.parent.tools", (request.tools ?? []).map((tool) => tool.name));
      return call("call_agent", "Agent", {
        description: "Make a file",
        prompt: "Create the file made-by-child, then report.",
        subagent_type: "general-purpose",
      });
    }
    const last = request.messages[request.messages.length - 1]!;
    out("A.parent.toolResult.role", last.role);
    out("A.parent.toolResult", text(last));
    return answer("Done.");
  });
  const kinds: string[] = [];
  const mainId = (a as { runtime?: { getSessionId?: () => string } }).runtime?.getSessionId?.();
  const result = await a.submitPrompt("Use an agent.", {
    onEvent: (event: { type: string; sessionId?: string; payload?: Record<string, unknown> }) => {
      const where = event.sessionId === mainId ? "main" : "child";
      const source = event.payload?.source === "subagent" ? "+mirror" : "";
      if (/subagent|tool_call|permission|turn_started|turn_complete/i.test(event.type)) kinds.push(`${where}:${event.type}${source}`);
    },
    requestPermission: async (request: Record<string, unknown>) => {
      out("A.permission.keys", Object.keys(request).sort());
      out("A.permission.toolName", request.toolName);
      out("A.permission.origin", request.origin);
      return { decision: "allow", resolvedAt: new Date() };
    },
  });
  out("A.response", result.response);
  out("A.events", kinds);
  out("A.calls", { parentCalls, childCalls });
  await (a as { close?: () => Promise<void> }).close?.();
}

// ---- B: Escape while the child waits on its model ----
{
  const controller = new AbortController();
  let parentCalls = 0;
  const b = await app("agent-probe-b", async (request) => {
    if (isChild(request.messages)) {
      setTimeout(() => controller.abort(new Error("user escape")), 200);
      await new Promise<void>((resolve) => {
        if (request.abortSignal?.aborted) resolve();
        request.abortSignal?.addEventListener("abort", () => resolve());
      });
      out("B.child.aborted", request.abortSignal?.aborted === true);
      throw request.abortSignal?.reason ?? new Error("aborted");
    }
    parentCalls++;
    return parentCalls === 1
      ? call("call_agent", "Agent", { description: "Wait", prompt: "Wait for a while." })
      : answer("after");
  });
  const started = Date.now();
  try {
    const result = await b.submitPrompt("Use an agent.", { abortSignal: controller.signal });
    out("B.result", result.response);
  } catch (error) {
    out("B.error", error instanceof Error ? `${error.name}: ${error.message}` : String(error));
  }
  out("B.parentCalls", parentCalls);
  out("B.ms.under.5000", Date.now() - started < 5000);
  await (b as { close?: () => Promise<void> }).close?.();
}

// ---- C: run_in_background ----
{
  let parentCalls = 0;
  const lasts: string[] = [];
  const c = await app("agent-probe-c", async (request) => {
    if (isChild(request.messages)) return answer("Background child result.");
    parentCalls++;
    lasts.push(text(request.messages[request.messages.length - 1]!));
    return parentCalls === 1
      ? call("call_bg", "Agent", { description: "Look around", prompt: "Look.", run_in_background: true })
      : answer(`parent ${parentCalls}`);
  });
  await c.submitPrompt("Start a background agent.", {});
  await new Promise((resolve) => setTimeout(resolve, 1500));
  out("C.parentCalls", parentCalls);
  out("C.launchResult", lasts[1]);
  out("C.lastHeads", lasts.map((last) => last.slice(0, 60)));
  out("C.notice", lasts.find((last) => last.includes("<task-notification>")));
  await (c as { close?: () => Promise<void> }).close?.();
}
// ---- D: an unknown and a loosely written agent type (BRIEF-6: the runner's profile match) ----
for (const type of ["nope", "GENERAL_purpose"]) {
  let parentCalls = 0;
  let childType = "";
  const d = await app(`agent-probe-d-${parentCalls}${type.length}`, async (request) => {
    if (isChild(request.messages)) {
      const system = request.messages.filter((m) => m.role === "system").map((m) => text(m)).join("");
      childType = system.includes("You are an agent for ZCode CLI") ? "general-purpose" : "other";
      return answer("ok");
    }
    parentCalls++;
    if (parentCalls === 1) return call("call_d", "Agent", { description: "x", prompt: "y", subagent_type: type });
    const last = request.messages[request.messages.length - 1]!;
    out(`D.${type}.result`, text(last).split("\nagentId:")[0]);
    return answer("done");
  });
  await d.submitPrompt("Use an agent.", {});
  out(`D.${type}.child`, childType);
  await (d as { close?: () => Promise<void> }).close?.();
}
process.exit(0);
