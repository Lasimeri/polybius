// What the original does with RespondToCoordinator (lane t3, BRIEF-9 part 2): the real bootstrap
// app with a scripted model and the CLI-like broker. Scenarios:
// F: a foreground child calls RespondToCoordinator, then answers; printed: the tool definition
//    the child's model gets, what the child reads, the parent's request after the Agent result.
// B: a background child responds after the parent's turn ended (idle parent); printed: the
//    parent's requests after that (does a turn start by itself, with what).
// Ids are replaced by <ID>, the scratch directory by <DIR>.
// Run: HOME=$PWD/lanes/t3/scratch/agent-probe ./x js --preload ./lanes/t3/sea_stub.ts
//      lanes/t3/respond_probe.ts
import { mkdirSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createInMemorySessionEventStore } = await import(
  `${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`
);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const dir = `${process.cwd()}/lanes/t3/scratch/respond-probe`;
mkdirSync(dir, { recursive: true });
const ids: string[] = [];
const scrub = (value: string) => {
  let s = value.split(dir).join("<DIR>").split(process.env.HOME ?? "<none>").join("<HOME>");
  s = s.replace(/agent_[0-9a-f-]{36}/g, (id) => {
    if (!ids.includes(id)) ids.push(id);
    return "<ID>";
  });
  s = s.replace(/response_[0-9a-f-]{36}/g, "<RESPONSE>");
  s = s.replace(/sess_[A-Za-z0-9_-]+/g, "<SESS>");
  s = s.replace(/<duration_ms>\d+<\/duration_ms>/g, "<duration_ms>N</duration_ms>");
  s = s.replace(/duration_ms: \d+/g, "duration_ms: N");
  s = s.replace(/[^\x00-\x7f]/g, (c) => `\\u{${c.charCodeAt(0).toString(16)}}`);
  return s;
};
const out = (label: string, value: unknown) => console.log(`${label}\t${scrub(JSON.stringify(value))}`);
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const isChild = (messages: Msg[]) =>
  messages.some((m) => m.role === "system" && text(m).includes("You are an agent for ZCode CLI"));
const isMemory = (messages: Msg[]) =>
  messages.some((m) => text(m).includes("You are now acting as the memory extraction subagent"));
const call = (id: string, name: string, input: unknown) => ({
  finishReason: "tool-calls",
  text: "",
  toolCalls: [{ id, name, input }],
  usage,
});
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });
const tail = (messages: Msg[], n: number) =>
  messages.slice(-n).map((m) => `${m.role}:${text(m).length > 2500 ? `${text(m).slice(0, 2500)}...` : text(m)}`);

let active: ((request: Record<string, unknown>) => Promise<unknown>) | undefined;
const permissionBroker = {
  requestPermission: async (request: Record<string, unknown>) => {
    const requestPermission = active;
    if (!requestPermission) {
      return {
        decision: "deny",
        reason: `No interactive approval handler configured for ${request.toolName}`,
        resolvedAt: new Date(),
      };
    }
    return await requestPermission(request);
  },
};
async function app(name: string, generateText: (request: { messages: Msg[]; tools?: unknown }) => Promise<unknown>) {
  return await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker,
    eventStore: createInMemorySessionEventStore(),
    modelExecutor: { generateText } as never,
    runtimeConfig: { workingDirectory: dir },
    sessionId: createSessionId(`respond-probe-${name}`),
  });
}
async function prompt(e: { submitPrompt: (p: string, o: object) => Promise<unknown> }, p: string) {
  active = async () => ({ decision: "allow", resolvedAt: new Date() });
  try {
    await e.submitPrompt(p, {});
  } finally {
    active = undefined;
  }
}
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const respond = { summary: "Halfway", message: "Found <two> files & more." };

{
  let parentCalls = 0;
  let childCalls = 0;
  const e = await app("F", async (request) => {
    if (isMemory(request.messages)) return answer("[]");
    if (isChild(request.messages)) {
      childCalls++;
      if (childCalls === 1) {
        const tools = request.tools as Record<string, unknown> | unknown[] | undefined;
        out("F.child.toolsShape", Array.isArray(tools) ? "array" : typeof tools);
        const list = Array.isArray(tools) ? tools : Object.entries(tools ?? {}).map(([k, v]) => ({ name: k, ...(v as object) }));
        out("F.child.toolNames", list.map((t) => (t as { name?: string }).name));
        out("F.child.respondTool", list.find((t) => (t as { name?: string }).name === "RespondToCoordinator"));
        return call("child_r", "RespondToCoordinator", respond);
      }
      out("F.child.2.tail", tail(request.messages, 2));
      return answer("child final");
    }
    parentCalls++;
    out(`F.parent.${parentCalls}.tail`, tail(request.messages, 3));
    return parentCalls === 1
      ? call("call_fg", "Agent", { description: "Look around", prompt: "List the files.", subagent_type: "general-purpose" })
      : answer(`parent ${parentCalls}`);
  });
  await prompt(e, "Start an agent.");
  await sleep(1000);
  out("F.parentCalls", parentCalls);
  await (e as { close?: () => Promise<void> }).close?.();
}

{
  let parentCalls = 0;
  let childCalls = 0;
  let release!: () => void;
  const parentDone = new Promise<void>((resolve) => {
    release = resolve;
  });
  const e = await app("B", async (request) => {
    if (isMemory(request.messages)) return answer("[]");
    if (isChild(request.messages)) {
      childCalls++;
      if (childCalls === 1) {
        await parentDone;
        return call("child_r", "RespondToCoordinator", respond);
      }
      await sleep(500);
      return answer("child final");
    }
    parentCalls++;
    out(`B.parent.${parentCalls}.tail`, tail(request.messages, 2));
    return parentCalls === 1
      ? call("call_bg", "Agent", {
          description: "Look around",
          prompt: "List the files.",
          subagent_type: "general-purpose",
          run_in_background: true,
        })
      : answer(`parent ${parentCalls}`);
  });
  await prompt(e, "Start a background agent.");
  release();
  await sleep(2500);
  out("B.parentCalls", parentCalls);
  out("B.childCalls", childCalls);
  await (e as { close?: () => Promise<void> }).close?.();
}
process.exit(0);
