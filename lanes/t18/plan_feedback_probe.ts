// Lane t18 run 14, item 1a: ExitPlanMode declined with feedback in the original's runtime.
// The original's assembled app with a scripted model: request 1 calls EnterPlanMode, request 2
// ExitPlanMode, request 3 answers. The broker denies ExitPlanMode with the source
// `plan_approval_feedback`. Printed: every session event of the tool calls, the steer and the
// permission, and the transcript the original's own reducer (tui/src/app-events.ts
// `applySessionEventToState`) folds from ALL the events, plus the last request's messages.
// Case PLAIN: the same without feedback (a plain decline).
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/plan_feedback_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const { applySessionEventToState } = await import(`${R}/tui/src/app-events.ts`);

const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}

const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const run = async (label: string, feedback: string | undefined) => {
  const dir = `${scratch}plan-feedback-${Date.now()}/project`;
  mkdirSync(dir, { recursive: true });
  let n = 0;
  let last: Array<{ role: string; content: unknown }> = [];
  async function* streamText(request: Record<string, unknown>) {
    n += 1;
    last = request.messages as typeof last;
    const call = (id: string, name: string, input: unknown) => ({ toolCall: { id, name, input }, type: "tool_call" });
    if (label === "WRITE" && n === 1) {
      yield call("call_w", "Write", { file_path: `${dir}/a.txt`, content: "one\n" });
      yield { finishReason: "tool-calls", type: "finish", usage };
    } else if (label === "WRITE") {
      yield { id: "t", type: "text_start" };
      yield { id: "t", text: "Not written.", type: "text_delta" };
      yield { id: "t", type: "text_end" };
      yield { finishReason: "stop", type: "finish", usage };
    } else if (n === 1) {
      yield call("call_0", "EnterPlanMode", {});
      yield { finishReason: "tool-calls", type: "finish", usage };
    } else if (n === 2) {
      yield call("call_1", "ExitPlanMode", { plan: "1. Read the file.\n2. Fix the typo." });
      yield { finishReason: "tool-calls", type: "finish", usage };
    } else {
      yield { id: "t", type: "text_start" };
      yield { id: "t", text: "I will revise the plan.", type: "text_delta" };
      yield { id: "t", type: "text_end" };
      yield { finishReason: "stop", type: "finish", usage };
    }
  }
  // The handlers of the original's terminal interface, as plain variables.
  const state: Record<string, unknown> = { messages: [], liveModelText: "", queuedInputs: [], networkRequests: [], todos: [], contextUsage: {} };
  const setter = (key: string) => (next: unknown) => {
    state[key] = typeof next === "function" ? (next as (v: unknown) => unknown)(state[key]) : next;
  };
  const handlers = {
    setActiveTurnId: setter("activeTurnId"), setCacheStats: setter("cacheStats"),
    setContextUsage: setter("contextUsage"), setLastError: setter("lastError"),
    setLiveModelText: setter("liveModelText"), setMessages: setter("messages"), setModel: setter("model"),
    setNetworkRequests: setter("networkRequests"), setQueuedInputs: setter("queuedInputs"),
    setStatus: setter("status"), setTodos: setter("todos"), setUsage: setter("usage"),
    assistantMessageIdsByToolCallId: new Map(), modifiedFileToolCallIds: new Set(), toolNamesById: new Map(),
    workspaceDirectory: dir,
  };
  const lines: string[] = [];
  const app = (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker: {
      requestPermission: async (request: { toolName: string }) =>
        request.toolName === "ExitPlanMode" || request.toolName === "Write"
          ? { decision: "deny", ...(feedback ? { reason: feedback, reasonSource: "plan_approval_feedback" } : {}), resolvedAt: new Date() }
          : { decision: "allow_once", resolvedAt: new Date() },
    },
    modelExecutor: { generateText: async () => ({ finishReason: "stop", text: "Title", usage }), streamText } as never,
    runtimeConfig: { workingDirectory: dir, modelStreaming: "on" },
    sessionId: createSessionId(`plan-${label.toLowerCase()}`),
  })) as Record<string, (...args: never[]) => Promise<unknown>>;
  const onEvent = (event: Record<string, unknown>) => {
    const type = String(event.type);
    applySessionEventToState(event as never, handlers as never);
    if (/tool_call|steer|permission|turn_/.test(type)) {
      lines.push(`${type} ${JSON.stringify(event.payload ?? {}).slice(0, 420)}`);
    }
  };
  const result = (await app.submitPrompt("Do the thing." as never, { onEvent } as never)) as Record<string, unknown>;
  console.log(`== ${label} response ${JSON.stringify(result.response)} requests ${n}`);
  for (const line of lines) console.log(line);
  console.log(`${label} REDUCER ${JSON.stringify(state.messages, null, 1)}`);
  console.log(`${label} REDUCER live ${JSON.stringify(state.liveModelText)} status ${JSON.stringify(state.status)} lastError ${JSON.stringify(state.lastError)}`);
  console.log(`${label} LAST MESSAGES ${JSON.stringify(last.slice(-3))}`);
};
await run("FEEDBACK", "Add a test step.");
await run("PLAIN", undefined);
// Case WRITE: a Write the user denies in the panel (no reason).
await run("WRITE", undefined);
process.exit(0);
