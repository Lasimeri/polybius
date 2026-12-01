// Lane t2, fifth brief, part 1: how the original treats a background subagent as a task. The real
// bootstrap app with a scripted model (the harness of lanes/t3/agent_probe.ts).
// E1: a background agent; TaskOutput while it runs (block false, block true with a short timeout),
//     then after it ended (block false, block true); the registry entry through its life; whether
//     the completion notice still reaches the model after the TaskOutput read.
// E2: TaskOutput block true that waits through the agent's end; does a notice follow?
// F:  a background agent whose model call fails: registry entry and notice.
// G:  TaskStop on a running background agent: its answer, the registry entry, the child's abort,
//     the notice; a second TaskStop; TaskOutput on the stopped task.
// S1: a foreground child starts a background Bash command and answers; the command ends after
//     the child ended (sealed: no child turn wakes). S1x: the same with the seal disabled (control).
// Run: HOME=<scratch> ./x js --preload ./lanes/t3/sea_stub.ts lanes/t2/agent_task_probe.ts
import { mkdirSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createInMemorySessionEventStore } = await import(
  `${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`
);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const { AgentRuntime } = await import(`${R}/bootstrap/node_modules/@zcode/core/src/runtime/agent-runtime.ts`);

const home = process.env.HOME ?? "";
if (!home.includes("/lanes/t2/scratch/")) throw new Error("HOME must be a scratch directory under lanes/t2/scratch");
mkdirSync(home, { recursive: true });
const dir = `${process.cwd()}/lanes/t2/scratch/agent-task-probe`;
mkdirSync(dir, { recursive: true });

type Msg = { role: string; content: unknown };
const usage = { inputTokens: 3, outputTokens: 4, totalTokens: 7 };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const isChild = (messages: Msg[]) =>
  messages.some((m) => m.role === "system" && text(m).includes("You are an agent for ZCode CLI"));
const call = (id: string, name: string, input: unknown) => ({
  finishReason: "tool-calls",
  text: "",
  toolCalls: [{ id, name, input }],
  usage,
});
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

// Normalizes ids, paths, dates and numbers that change per run.
const subst: Array<[string, string]> = [];
const norm = (value: unknown): string => {
  let s = JSON.stringify(value, (key, v) => {
    if (v instanceof Date) return "<date>";
    if (key === "messageSink") return "<sink>";
    if (key === "traceContext" && v && typeof v === "object") return `<trace:${Object.keys(v).sort().join(",")}>`;
    if ((key === "durationMs" || key === "totalDurationMs" || key === "startedAt" || key === "completedAt" || key === "offPeakTaskId") && typeof v === "number") return "<n>";
    return v;
  });
  for (const [from, to] of subst) s = s.split(from).join(to);
  s = s.split(home).join("<HOME>");
  s = s.replace(/<duration_ms>\d+<\/duration_ms>/g, "<duration_ms>N</duration_ms>");
  s = s.replace(/duration_ms: \d+/g, "duration_ms: N");
  return s;
};
const out = (label: string, value: unknown) => console.log(`${label}\t${norm(value)}`);
const lastTexts = (messages: Msg[], n: number) => messages.slice(-n).map((m) => `${m.role}:${text(m)}`);
const lastTool = (messages: Msg[]) => text([...messages].reverse().find((m) => m.role === "tool") ?? { role: "", content: "" });
const agentIdOf = (s: string) => /agentId: (\S+)/.exec(s)?.[1] ?? "";
const permissionBroker = {
  requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }),
};

async function app(name: string, generate: (request: { messages: Msg[]; abortSignal?: AbortSignal }) => Promise<unknown>) {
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
const registryOf = (a: unknown) =>
  (a as { runtime: { runtimeTaskRegistry: { get(id: string): Record<string, unknown> | undefined; all(): Record<string, unknown> } } }).runtime
    .runtimeTaskRegistry;
const close = async (a: unknown) => (a as { close?: () => Promise<void> }).close?.();
const waitFor = async (check: () => boolean, ms = 5000) => {
  const started = Date.now();
  while (!check() && Date.now() - started < ms) await sleep(20);
  return check();
};
const rememberIds = (id: string, task: Record<string, unknown> | undefined, tag: string) => {
  subst.push([id, `<${tag}>`]);
  const child = task?.childSessionId;
  if (typeof child === "string") subst.push([child, `<${tag}_CHILD>`]);
};

// ---- E1: TaskOutput while running and after the end ----
{
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  let parentCalls = 0;
  let id = "";
  let a: unknown;
  a = await app("agent-task-probe-e1", async (request) => {
    if (isChild(request.messages)) {
      await gate;
      return answer("Background child result.\nSecond line <b>&");
    }
    parentCalls++;
    const last = request.messages[request.messages.length - 1]!;
    switch (parentCalls) {
      case 1:
        return call("call_bg", "Agent", { description: "Look around", prompt: "Look.", run_in_background: true });
      case 2: {
        id = agentIdOf(text(last));
        rememberIds(id, registryOf(a).get(id), "AGENT_E1");
        out("E1.launch", text(last));
        out("E1.registry.running", registryOf(a).get(id));
        return call("call_to1", "TaskOutput", { task_id: id, block: false });
      }
      case 3:
        out("E1.taskOutput.running.blockFalse", text(last));
        return call("call_to2", "TaskOutput", { task_id: id, block: true, timeout: 300 });
      case 4: {
        out("E1.taskOutput.running.blockTrue300", text(last));
        release();
        await waitFor(() => registryOf(a).get(id)?.status === "completed");
        out("E1.registry.completed", registryOf(a).get(id));
        return call("call_to3", "TaskOutput", { task_id: id, block: false });
      }
      case 5:
        out("E1.taskOutput.ended.blockFalse", lastTool(request.messages));
        out("E1.call5.notice", text(last));
        out("E1.registry.afterRead", { notified: registryOf(a).get(id)?.notified });
        out("E1.call5.tail", lastTexts(request.messages, 3).map((s) => s.slice(0, 90)));
        return call("call_to4", "TaskOutput", { task_id: id, block: true, timeout: 1000 });
      case 6:
        out("E1.taskOutput.ended.blockTrue", text(last));
        out("E1.call6.tail", lastTexts(request.messages, 3).map((s) => s.slice(0, 90)));
        return answer("done");
      default:
        out(`E1.call${parentCalls}.last`, text(last));
        return answer(`parent ${parentCalls}`);
    }
  });
  await (a as { submitPrompt: (p: string, o: unknown) => Promise<unknown> }).submitPrompt("Start a background agent.", {});
  await sleep(1200);
  out("E1.parentCalls", parentCalls);
  out("E1.registry.final", registryOf(a).get(id));
  await close(a);
}

// ---- E2: TaskOutput block true that waits through the end ----
{
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  let parentCalls = 0;
  let id = "";
  let a: unknown;
  a = await app("agent-task-probe-e2", async (request) => {
    if (isChild(request.messages)) {
      await gate;
      return answer("E2 result.");
    }
    parentCalls++;
    const last = request.messages[request.messages.length - 1]!;
    if (parentCalls === 1)
      return call("call_bg", "Agent", { description: "Wait through", prompt: "Look.", run_in_background: true });
    if (parentCalls === 2) {
      id = agentIdOf(text(last));
      rememberIds(id, registryOf(a).get(id), "AGENT_E2");
      setTimeout(release, 250);
      return call("call_to", "TaskOutput", { task_id: id, block: true, timeout: 5000 });
    }
    if (parentCalls === 3) {
      out("E2.taskOutput.waited", lastTool(request.messages));
      out("E2.call3.tail", lastTexts(request.messages, 3).map((s) => s.slice(0, 90)));
      return answer("done");
    }
    out(`E2.call${parentCalls}.last`, text(last));
    return answer(`parent ${parentCalls}`);
  });
  await (a as { submitPrompt: (p: string, o: unknown) => Promise<unknown> }).submitPrompt("Start.", {});
  await sleep(1200);
  out("E2.parentCalls", parentCalls);
  out("E2.registry.final", registryOf(a).get(id));
  await close(a);
}

// ---- F: a failed background agent ----
{
  let parentCalls = 0;
  let id = "";
  let a: unknown;
  a = await app("agent-task-probe-f", async (request) => {
    if (isChild(request.messages)) {
      await sleep(100);
      throw new Error("child model failed");
    }
    parentCalls++;
    const last = request.messages[request.messages.length - 1]!;
    if (parentCalls === 1)
      return call("call_bg", "Agent", { description: "Fail soon", prompt: "Fail.", run_in_background: true });
    if (parentCalls === 2) {
      id = agentIdOf(text(last));
      rememberIds(id, registryOf(a).get(id), "AGENT_F");
      return answer("waiting");
    }
    out(`F.call${parentCalls}.last`, text(last));
    out(`F.call${parentCalls}.roles`, request.messages.slice(-3).map((m) => m.role));
    return answer(`parent ${parentCalls}`);
  });
  await (a as { submitPrompt: (p: string, o: unknown) => Promise<unknown> }).submitPrompt("Start.", {});
  await sleep(1500);
  out("F.parentCalls", parentCalls);
  out("F.registry.final", registryOf(a).get(id));
  await close(a);
}

// ---- G: TaskStop on a running background agent ----
{
  let parentCalls = 0;
  let childAborted = "no";
  let id = "";
  let a: unknown;
  a = await app("agent-task-probe-g", async (request) => {
    if (isChild(request.messages)) {
      await new Promise<void>((resolve) => {
        if (request.abortSignal?.aborted) resolve();
        request.abortSignal?.addEventListener("abort", () => resolve());
      });
      const reason = request.abortSignal?.reason;
      childAborted = reason instanceof Error ? `${reason.name}: ${reason.message}` : String(reason);
      throw reason ?? new Error("aborted");
    }
    parentCalls++;
    const last = request.messages[request.messages.length - 1]!;
    switch (parentCalls) {
      case 1:
        return call("call_bg", "Agent", { description: "Stop me", prompt: "Wait.", run_in_background: true });
      case 2:
        id = agentIdOf(text(last));
        rememberIds(id, registryOf(a).get(id), "AGENT_G");
        await sleep(100);
        return call("call_stop", "TaskStop", { task_id: id });
      case 3:
        await sleep(100);
        out("G.taskStop", lastTool(request.messages));
        out("G.call3.notice", text(last));
        out("G.childAborted", childAborted);
        out("G.registry.stopped", registryOf(a).get(id));
        out("G.call3.tail", lastTexts(request.messages, 3).map((s) => s.slice(0, 120)));
        return call("call_stop2", "TaskStop", { task_id: id });
      case 4:
        out("G.taskStop.second", text(last));
        out("G.call4.tail", lastTexts(request.messages, 3).map((s) => s.slice(0, 120)));
        return call("call_to", "TaskOutput", { task_id: id, block: false });
      case 5:
        out("G.taskOutput.stopped", text(last));
        out("G.call5.tail", lastTexts(request.messages, 3).map((s) => s.slice(0, 120)));
        return answer("done");
      default:
        out(`G.call${parentCalls}.last`, text(last));
        return answer(`parent ${parentCalls}`);
    }
  });
  await (a as { submitPrompt: (p: string, o: unknown) => Promise<unknown> }).submitPrompt("Start.", {});
  await sleep(1200);
  out("G.parentCalls", parentCalls);
  out("G.registry.final", registryOf(a).get(id));
  // The notices the model read, in full.
  await close(a);
}

// ---- S1 / S1x: a foreground child's background Bash ends after the child ended ----
for (const sealed of [true, false]) {
  const tag = sealed ? "S1" : "S1x";
  let sealCalls: string[] = [];
  const enqueued: string[] = [];
  let parentCalls = 0;
  let childCalls = 0;
  const childLasts: string[] = [];
  let a: unknown;
  a = await app(`agent-task-probe-${tag.toLowerCase()}`, async (request) => {
    if (isChild(request.messages)) {
      childCalls++;
      childLasts.push(text(request.messages[request.messages.length - 1]!).slice(0, 160));
      if (childCalls === 1)
        return call("child_bash", "Bash", {
          command: "sleep 0.6; echo sealed-done",
          description: "Sleep then print",
          run_in_background: true,
        });
      return answer("child done");
    }
    parentCalls++;
    if (parentCalls === 1)
      return call("call_fg", "Agent", { description: "Bash child", prompt: "Run a command in the background." });
    return answer("parent done");
  });
  // The class the app really uses (the import above may be another module instance).
  const proto = Object.getPrototypeOf((a as { runtime: object }).runtime) as {
    sealBackgroundTaskNotifications: (input: unknown) => void;
    enqueueBackgroundTaskNotification: (input: unknown) => void;
  };
  out(`${tag}.sameClass`, proto === AgentRuntime.prototype);
  const originalSeal = proto.sealBackgroundTaskNotifications;
  const originalEnqueue = proto.enqueueBackgroundTaskNotification;
  proto.sealBackgroundTaskNotifications = function (this: unknown, input: { reason: string }) {
    sealCalls.push(input.reason);
    if (sealed) originalSeal.call(this, input);
  };
  proto.enqueueBackgroundTaskNotification = function (
    this: { sessionId?: string },
    input: { toolName?: string; taskId?: string },
  ) {
    enqueued.push(`${String(this.sessionId).includes("subagent") ? "child" : "parent"}:${input.toolName}`);
    originalEnqueue.call(this, input);
  };
  await (a as { submitPrompt: (p: string, o: unknown) => Promise<unknown> }).submitPrompt("Use an agent.", {});
  await sleep(2000);
  out(`${tag}.sealCalls`, sealCalls);
  out(`${tag}.enqueued`, enqueued);
  out(`${tag}.calls`, { childCalls, parentCalls });
  out(`${tag}.childLasts`, childLasts.map((s) => s.replace(/exec_[0-9a-f-]+/g, "<EXEC>").slice(0, 60)));
  proto.sealBackgroundTaskNotifications = originalSeal;
  proto.enqueueBackgroundTaskNotification = originalEnqueue;
  sealCalls = [];
  await close(a);
}
process.exit(0);
