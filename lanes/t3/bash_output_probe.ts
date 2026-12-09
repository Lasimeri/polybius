// BRIEF-24 (lane t3): what the original's TUI shows of a Bash call's output in the MAIN
// transcript. The real bootstrap app with a scripted model runs, in one turn, one call per step:
// a few lines, no output, a failing command, 500 lines, a line longer than the width, a command
// that runs for four seconds (frames while it runs, before and after its first progress event),
// a background command, and TaskOutput on it; then the answer. The original's TuiApp is rendered
// with opentui's test renderer (lanes/t3/child_view_probe.ts technique). Then the same session is
// reopened (`initialResult.restoredMessages` from `loadSessionTranscript`, as the CLI's
// `/resume` hands it to the TUI) and drawn again. Printed: every result's content, every
// progress payload of the long command, the restored tool parts, and the frames (to
// <base>/frames.txt as `<label>|<row>|<text>`, blank rows left out).
// Run (fresh HOME under the probe's directory):
// env -i HOME=$PWD/lanes/t3/scratch/bash-output-probe/home PATH=$PATH TERM=dumb ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/bash_output_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const React = (await import(`${ROOT}/node_modules/react/index.js`)).default;
const { act } = await import(`${ROOT}/node_modules/react/index.js`);
const { testRender } = await import(`${ROOT}/node_modules/@mbears/opentui-react/test-utils.js`);
const { TuiApp } = await import(`${R}/tui/src/app.tsx`);
const { createRegistryBackedTestApp, createTestProviderRegistry } = await import(
  `${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`
);
const { createInMemorySessionEventStore } = await import(
  `${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`
);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const base = `${process.cwd()}/lanes/t3/scratch/bash-output-probe`;
const home = process.env.HOME ?? "";
if (!home.startsWith(base)) throw new Error(`HOME must be under ${base}`);
const project = `${base}/project`;
mkdirSync(project, { recursive: true });
mkdirSync(home, { recursive: true });
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const mask = (s: string) =>
  s
    .replaceAll(base, "<base>")
    .replaceAll(process.env.TMPDIR ?? "<no tmpdir>", "<tmp>")
    .replace(/exec_[0-9a-f-]{36}/g, "<task>")
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>")
    .replace(/sess_[\w-]+/g, "<sess>");

type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
const call = (id: string, name: string, input: unknown) => ({ finishReason: "tool-calls", text: "", toolCalls: [{ id, name, input }], usage });
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });
const LONG = "printf 'w%03d ' $(seq 1 60); echo";
const steps: Array<(messages: Msg[]) => unknown> = [
  () => call("c_few", "Bash", { command: "printf 'one\\ntwo\\nthree\\n'", description: "Three lines" }),
  () => call("c_empty", "Bash", { command: "true", description: "Nothing" }),
  () => call("c_fail", "Bash", { command: "echo partial; echo oops >&2; exit 3", description: "Fail" }),
  () => call("c_many", "Bash", { command: "seq 1 500", description: "Many lines" }),
  () => call("c_long", "Bash", { command: LONG, description: "One long line" }),
  () => call("c_huge", "Bash", { command: "seq 1 8000", description: "Over the cap" }),
  () => call("c_run", "Bash", { command: "printf 'r1\\nr2\\n'; sleep 4; echo r3", description: "Runs four seconds" }),
  () => call("c_bg", "Bash", { command: "echo bg-start; sleep 1; seq 1 12", description: "Background", run_in_background: true }),
  (messages) => {
    const last = text(messages[messages.length - 1]!);
    const id = /with ID: ([^.\s"]+)/.exec(last)?.[1] ?? "missing";
    return call("c_task", "TaskOutput", { task_id: id, block: true, timeout: 10000 });
  },
  () => answer("all done"),
];
let requests = 0;
const generate = async (request: { messages: Msg[] }) => {
  const step = steps[requests] ?? (() => answer("extra"));
  requests++;
  return step(request.messages);
};

const sinks = new Set<(event: unknown) => void>();
const started = new Set<string>();
const permissionBroker = {
  requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }),
};
const store = createInMemorySessionEventStore();
const sessionId = createSessionId(`bash-output-probe-${Date.now()}`);
const makeApp = async (resume: boolean) =>
  await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: { HOME: home, PATH: process.env.PATH ?? "" },
    permissionBroker,
    eventStore: store,
    eventSink: {
      onSessionEvent: (event: { type: string; payload?: Record<string, unknown> }) => {
        const p = event.payload ?? {};
        const id = String(p.toolCallId ?? "");
        if (event.type === "tool_call_started") started.add(id);
        if (event.type === "tool_call_progress")
          out(`PROGRESS.${id}`, JSON.parse(mask(JSON.stringify({ outputPreview: p.outputPreview, stdoutTail: p.stdoutTail, stderrTail: p.stderrTail, elapsed: typeof p.elapsedMs }))));
        if (event.type === "tool_call_result" || event.type === "tool_call_error") {
          const r = p.result as { content?: unknown; isError?: unknown } | undefined;
          out(`EV.${event.type}.${id}`, JSON.parse(mask(JSON.stringify({ content: r?.content, isError: r?.isError, error: p.error }))));
        }
        for (const sink of sinks) sink(event);
      },
    },
    providerRegistry: createTestProviderRegistry([{ providerId: "zai", modelId: "glm-4.6" }]),
    modelExecutor: { generateText: generate } as never,
    runtimeConfig: { workingDirectory: project },
    sessionId,
    resume,
  });

type View = Awaited<ReturnType<typeof testRender>>;
const frames: string[] = [];
let last = "";
const frame = async (view: View, label: string) => {
  await act(async () => {
    await view.renderOnce();
  });
  last = view.captureCharFrame();
  last.split("\n").forEach((line: string, row: number) => {
    const trimmed = line.trimEnd();
    if (trimmed) frames.push(`${label}|${String(row).padStart(3, "0")}|${mask(trimmed)}`);
  });
  writeFileSync(`${base}/frames.txt`, `${frames.join("\n")}\n`);
};
const watchdog = setTimeout(() => {
  console.log("WATCHDOG: the probe did not finish in 90 s");
  process.exit(2);
}, 90_000);
const settle = async (view: View, ms = 150) => {
  for (let i = 0; i < ms / 10; i++)
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 10));
      await view.renderOnce();
    });
};
const until = async (view: View, what: string, done: () => boolean) => {
  const deadline = Date.now() + 20000;
  while (!done() && Date.now() < deadline) {
    await settle(view, 10);
    last = view.captureCharFrame();
  }
  if (!done()) {
    console.log(`TIMEOUT ${what} requests=${requests}`);
    process.exit(3);
  }
};
const HEIGHT = 400;
const WIDTH = 100;
const render = async (app: { submitPrompt: (p: string, o: unknown) => Promise<unknown> }, initialResult?: unknown) => {
  const options = {
    initialMode: "build",
    noColor: true,
    stderr: process.stderr,
    stdin: process.stdin,
    stdout: process.stdout,
    workspaceDirectory: project,
    getMainSessionId: () => sessionId,
    subscribeSessionEvents: (sink: (event: unknown) => void) => {
      sinks.add(sink);
      return () => sinks.delete(sink);
    },
    setMode: async (mode: string) => ({ mode }),
    ...(initialResult ? { initialResult } : {}),
    submitPrompt: async (prompt: string | { text: string }, opts: { onEvent?: (e: unknown) => void; abortSignal?: AbortSignal }) =>
      app.submitPrompt(typeof prompt === "string" ? prompt : prompt.text, { onEvent: opts.onEvent, abortSignal: opts.abortSignal }),
  };
  let view!: View;
  await act(async () => {
    view = await testRender(
      React.createElement(TuiApp, { copySelection: async () => ({ kind: "empty" }), hasCopyableSelection: () => false, onExit: () => undefined, options }),
      { height: HEIGHT, width: WIDTH, kittyKeyboard: true, otherModifiersMode: true },
    );
    await view.renderOnce();
  });
  return view;
};

// ---- A: the turn ----
const a = await makeApp(false);
const view = await render(a);
await act(async () => {
  await view.mockInput.typeText("Run them.");
});
await act(async () => {
  view.mockInput.pressEnter();
});
await until(view, "the long command's start", () => started.has("c_run"));
const t0 = Date.now();
await settle(view, 1000);
await frame(view, `A1.running-${Math.round((Date.now() - t0) / 500) * 500}ms`);
await settle(view, Math.max(0, 3400 - (Date.now() - t0)));
await frame(view, `A2.running-${Math.round((Date.now() - t0) / 500) * 500}ms`);
await until(view, "the turn's end", () => requests >= steps.length && last.includes("all done"));
await settle(view, 400);
await frame(view, "A3.ended");
await act(async () => {
  view.renderer.destroy();
});
await (a as { close?: () => Promise<void> }).close?.();

// ---- R: the session reopened ----
sinks.clear();
const b = await makeApp(true);
const restored = await (b as { loadSessionTranscript: () => Promise<unknown[]> }).loadSessionTranscript();
for (const message of restored as Array<{ parts?: Array<Record<string, unknown>> }>)
  for (const part of message.parts ?? [])
    if (part.type === "tool")
      out(`RESTORED.${String(part.toolCallId)}`, JSON.parse(mask(JSON.stringify({ status: part.status, output: part.output, error: part.error, title: part.title }))));
const reopened = await render(b, { response: "", restoredMessages: restored, resetSessionProjection: true });
await settle(reopened, 300);
await frame(reopened, "R1.reopened");
await act(async () => {
  reopened.renderer.destroy();
});
await (b as { close?: () => Promise<void> }).close?.();
clearTimeout(watchdog);
console.log("DONE");
process.exit(0);
