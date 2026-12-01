// What the original's terminal interface does with a prompt sent with Enter while a turn runs:
// the TUI's busy path (`submitDuringActiveTurn`, app-submit.ts) on the real app's `sendInput`
// (input-facade.ts, core `admitPrompt` with delivery "auto"), the TUI's event handling of the
// queue (app-events.ts `applySessionEventToState`), whether the queued text ever reaches the
// model (a second model call), and the panel's English texts.
// Run: HOME=<scratch> ./x js lanes/t3/queue_probe.ts
import { mkdirSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createInMemorySessionEventStore } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`).catch(
  async () => await import("@zcode/adapters/storage"),
);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`).catch(
  async () => await import("@zcode/contracts"),
);
const { submitDuringActiveTurn } = await import(`${R}/tui/src/app-submit.ts`);
const { applySessionEventToState } = await import(`${R}/tui/src/app-events.ts`);
const { DEFAULT_TUI_COPY } = await import(`${R}/tui/src/app-locale.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const deferred = () => {
  let resolve!: () => void;
  const promise = new Promise<void>((r) => (resolve = r));
  return { promise, resolve };
};
const dir = `${process.cwd()}/lanes/t3/scratch/queue-probe`;
mkdirSync(dir, { recursive: true });

out("copy.queuedTitle(1)", DEFAULT_TUI_COPY.input.queuedTitle(1));
out("copy.queuedTitle(2)", DEFAULT_TUI_COPY.input.queuedTitle(2));
out("copy.queuedSubmitHint", DEFAULT_TUI_COPY.input.queuedSubmitHint);
out("copy.queuedMore(2)", DEFAULT_TUI_COPY.input.queuedMore(2));
// The row cut of QueuedInputRow: truncateDisplay(text, max(12, width - 4)), index `1.` padded to 4.
const { truncateDisplay } = await import(`${R}/tui/src/app-terminal-width.ts`);
out("row.cut(20)", truncateDisplay("x".repeat(30), Math.max(12, 20 - 4)));
out("row.cut(5)", truncateDisplay("x".repeat(30), Math.max(12, 5 - 4)));
out("row.cut(80)", truncateDisplay("x".repeat(30), Math.max(12, 80 - 4)));
out("row.index", "1.".padEnd(4));
out("copy.busyPlaceholder", DEFAULT_TUI_COPY.input.busyPlaceholder);
out("copy.placeholder", DEFAULT_TUI_COPY.input.placeholder);
// The status of a second queued input (the runtime answers queueLength 2).
{
  const seen: string[] = [];
  let box = "third";
  await submitDuringActiveTurn({
    applyResult: () => undefined,
    applySessionEvent: () => undefined,
    draftAttachments: [],
    messageInsertIndex: 0,
    options: { sendInput: async () => ({ kind: "queued", pendingInputId: "p2", queueLength: 2 }) } as never,
    requestPermission: (async () => ({})) as never,
    setDraftValue: (value: string) => (box = value),
    setLastError: () => undefined,
    setMessages: () => undefined,
    setQueuedInputs: () => undefined,
    setStatus: (status: string) => seen.push(status),
    text: "third",
  });
  out("status.queued2", { statuses: seen, box });
}

const modelStarted = deferred();
const finishFirst = deferred();
let calls = 0;
const requests: unknown[] = [];
const app = await createRegistryBackedTestApp({
  skipUserConfig: true,
  env: {},
  eventStore: createInMemorySessionEventStore(),
  modelExecutor: {
    async generateText(request: { messages: Array<{ content: unknown; role: string }> }) {
      calls++;
      requests.push(request.messages.map((m) => `${m.role}:${typeof m.content === "string" ? m.content.slice(0, 40) : "[parts]"}`));
      if (calls === 1) {
        modelStarted.resolve();
        await finishFirst.promise;
        return { finishReason: "stop", text: "first answer", usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 } };
      }
      return { finishReason: "stop", text: "second answer", usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 } };
    },
  } as never,
  runtimeConfig: { workingDirectory: dir },
  sessionId: createSessionId("queue-probe"),
});

// The TUI's state, as its React setters would hold it.
let messages: unknown[] = [];
let queued: Array<{ id: string; text: string }> = [];
let draft = "second prompt";
const statuses: string[] = [];
const eventTypes: string[] = [];
const apply = <T>(current: T, next: T | ((value: T) => T)) =>
  typeof next === "function" ? (next as (value: T) => T)(current) : next;
let activeTurnId: string | undefined;
const handlers = {
  setActiveTurnId: (id: string | undefined) => (activeTurnId = id),
  setCacheStats: () => undefined,
  setContextUsage: () => undefined,
  setLastError: () => undefined,
  setLiveModelText: () => undefined,
  setMessages: (next: never) => (messages = apply(messages, next)),
  setModel: () => undefined,
  setThoughtLevel: () => undefined,
  setModifiedFiles: () => undefined,
  setNetworkRequests: () => undefined,
  setQueuedInputs: (next: never) => (queued = apply(queued, next)),
  setStatus: (status: string) => statuses.push(status),
  setTodos: () => undefined,
  setUsage: () => undefined,
  assistantMessageIdsByToolCallId: new Map(),
  toolNamesById: new Map(),
};
const onEvent = (event: { type: string }) => {
  eventTypes.push(event.type);
  applySessionEventToState(event as never, handlers as never);
};

const pending = app.submitPrompt("first prompt", { onEvent });
await modelStarted.promise;
await submitDuringActiveTurn({
  activeTurnId,
  applyResult: () => out("busy.applyResult", "called"),
  applySessionEvent: onEvent,
  draftAttachments: [],
  messageInsertIndex: 0,
  options: { sendInput: (input: unknown, options: unknown) => app.sendInput(input, options) } as never,
  requestPermission: (async () => ({ behavior: "deny" })) as never,
  setDraftValue: (value: string) => (draft = value),
  setLastError: () => undefined,
  setMessages: handlers.setMessages,
  setQueuedInputs: handlers.setQueuedInputs,
  setStatus: handlers.setStatus,
  text: "second prompt",
});
out("busy.draft", draft);
out("busy.statuses", statuses);
out("busy.queued", queued.map((item) => item.text));
out("busy.messages", messages.length);
finishFirst.resolve();
const result = await pending;
out("first.response", result.response);
out("afterTurn.queued", queued.map((item) => item.text));
await new Promise((resolve) => setTimeout(resolve, 1500));
out("after1500ms.modelCalls", calls);
out("after1500ms.requests", requests);
out("steerEvents", eventTypes.filter((type) => /steer|turn_started|turn_complete|TurnSteer|TurnStarted|TurnComplete/i.test(type)));
out("statuses.all", statuses);
// Without a busy turn: the same call starts a turn.
const idle = await app.sendInput("third prompt", { delivery: "auto" });
out("idle.kind", idle.kind);
if (idle.kind === "started_turn") await idle.completion;
out("idle.modelCalls", calls);
await (app as { close?: () => Promise<void> }).close?.();

// A turn that calls a tool after the input was queued ("Submitted after the next tool call."):
// does the request after the tool result carry the queued text?
{
  const started = deferred();
  const release = deferred();
  let count = 0;
  const seen: string[][] = [];
  const app2 = await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    eventStore: createInMemorySessionEventStore(),
    modelExecutor: {
      async generateText(request: { messages: Array<{ content: unknown; role: string }> }) {
        count++;
        seen.push(request.messages.slice(-3).map((m) => `${m.role}:${typeof m.content === "string" ? m.content.slice(0, 40) : JSON.stringify(m.content).slice(0, 60)}`));
        const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
        if (count === 1) {
          started.resolve();
          await release.promise;
          return { finishReason: "tool-calls", text: "", toolCalls: [{ id: "call_1", name: "TodoRead", input: {} }], usage };
        }
        return { finishReason: "stop", text: `answer ${count}`, usage };
      },
    } as never,
    runtimeConfig: { workingDirectory: dir },
    sessionId: createSessionId("queue-probe-tool"),
  });
  const kinds: string[] = [];
  const turn = app2.submitPrompt("first prompt", { onEvent: (event: { type: string }) => kinds.push(event.type) });
  await started.promise;
  const queuedResult = await app2.sendInput("second prompt", { delivery: "auto" });
  out("tool.sendInput", { kind: queuedResult.kind, queueLength: queuedResult.queueLength });
  release.resolve();
  const done = await turn;
  out("tool.response", done.response);
  await new Promise((resolve) => setTimeout(resolve, 1500));
  out("tool.modelCalls", count);
  out("tool.requestTails", seen);
  out("tool.steerEvents", kinds.filter((type) => /steer|turn_started|turn_complete/i.test(type)));
  await (app2 as { close?: () => Promise<void> }).close?.();
}
process.exit(0);
