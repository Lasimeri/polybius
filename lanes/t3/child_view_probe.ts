// The child view of the original (lane t3, BRIEF-18 part 2): the real bootstrap app with a
// scripted model runs a foreground subagent; the original's TuiApp is rendered with opentui's
// test renderer on the app's readers (`readSubagents`, `readSubagentTranscript`) and its session
// events. Printed: the sidebar rows, the view while the child runs, typed input while it is open,
// the child's approval, leaving by Escape and by the back row, the ended child, and a reopened
// session's child. Frames are printed as `<label>|<row>|<text>` (blank rows left out).
// Run: HOME=$PWD/lanes/t3/scratch/child-view-probe/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/child_view_probe.ts
import { mkdirSync, writeFileSync, existsSync } from "node:fs";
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

const base = `${process.cwd()}/lanes/t3/scratch/child-view-probe`;
const home = process.env.HOME ?? "";
if (!home.startsWith(base)) throw new Error(`HOME must be under ${base}`);
const project = `${base}/project`;
mkdirSync(project, { recursive: true });
mkdirSync(home, { recursive: true });
writeFileSync(`${project}/note.txt`, "hi\n");
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const mask = (s: string) => s.replaceAll(base, "<base>").replace(/agent_[0-9a-f-]{36}/g, "<id>").replace(/sess_[\w-]+/g, "<sess>");

type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
const call = (id: string, name: string, input: unknown) => ({ finishReason: "tool-calls", text: "", toolCalls: [{ id, name, input }], usage });
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });
const gate = () => {
  let open!: () => void;
  const opened = new Promise<void>((resolve) => (open = resolve));
  return { open, opened };
};
const gates = { first: gate(), second: gate() };
let childRequests = 0;
let parentRequests = 0;
const generate = async (request: { messages: Msg[]; tools?: Array<{ name: string }> }) => {
  const child = (request.tools ?? []).some((t) => t.name === "RespondToCoordinator");
  if (child) {
    childRequests++;
    if (childRequests === 1) {
      await gates.first.opened;
      return call("c_touch", "Bash", { command: "touch made-by-child", description: "Make a file" });
    }
    await gates.second.opened;
    return answer("The file is made.");
  }
  parentRequests++;
  // Every non-child request: its tools, its message count and the tail of its last message
  // (BRIEF-19 answer 4: what the parent's third request is).
  const lastMessage = request.messages[request.messages.length - 1];
  out(`REQ.parent.${parentRequests}`, {
    tools: (request.tools ?? []).length,
    messages: request.messages.length,
    roles: request.messages.map((m) => m.role).join(","),
    head: lastMessage ? mask(text(lastMessage)).slice(0, 300) : "",
    last: lastMessage ? mask(text(lastMessage)).slice(-300) : "",
  });
  if (parentRequests === 1)
    return call("call_agent", "Agent", { description: "Inspect notes", prompt: "Make the file, then report.", subagent_type: "general-purpose" });
  return answer("parent done");
};

const sinks = new Set<(event: unknown) => void>();
const sessionsSeen = new Map<string, number>();
let tuiRequestPermission: ((request: unknown, options?: unknown) => Promise<unknown>) | undefined;
const permissionBroker = {
  requestPermission: async (request: Record<string, unknown>, options?: unknown) => {
    out("PERMISSION", { tool: request.toolName, origin: (request as { origin?: unknown }).origin ? "child" : "main" });
    return tuiRequestPermission ? tuiRequestPermission(request, options) : { decision: "allow", resolvedAt: new Date() };
  },
};
const store = createInMemorySessionEventStore();
const sessionId = createSessionId(`child-view-probe-${Date.now()}`);
const makeApp = async (resume: boolean) =>
  await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: { HOME: home, PATH: process.env.PATH ?? "" },
    permissionBroker,
    eventStore: store,
    eventSink: {
      onSessionEvent: (event: { sessionId?: string; type: string }) => {
        const who = event.sessionId === sessionId ? "main" : "other";
        sessionsSeen.set(`${who}:${event.type}`, (sessionsSeen.get(`${who}:${event.type}`) ?? 0) + 1);
        if (who === "other") {
          const p = (event as { payload?: Record<string, unknown> }).payload ?? {};
          const r = p.result as { content?: unknown } | undefined;
          out("EV", mask(`${event.type} ${String(p.kind ?? "")} ${String(p.toolName ?? "")} ${typeof r?.content === "string" ? r.content.slice(0, 60) : ""} ${String(p.source ?? "")}`));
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
let last = "";
const frame = async (view: View, label: string) => {
  await act(async () => {
    await view.renderOnce();
  });
  last = view.captureCharFrame();
  last.split("\n").forEach((line: string, row: number) => {
    const trimmed = line.trimEnd();
    if (trimmed) frames.push(`${label}|${String(row).padStart(2, "0")}|${mask(trimmed)}`);
  });
  writeFileSync(`${base}/frames.txt`, `${frames.join("\n")}\n`);
};
// The frames go to <base>/frames.txt (long); stdout keeps the facts.
const frames: string[] = [];
const watchdog = setTimeout(() => {
  console.log("WATCHDOG: the probe did not finish in 90 s");
  process.exit(2);
}, 90_000);
const find = (needle: string): [number, number] => {
  const rows = last.split("\n");
  for (let y = 0; y < rows.length; y++) {
    const x = rows[y]!.indexOf(needle);
    if (x >= 0) return [x, y];
  }
  throw new Error(`not on the screen: ${needle}`);
};
const settle = async (view: View, ms = 150) => {
  for (let i = 0; i < ms / 10; i++)
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 10));
      await view.renderOnce();
    });
};
const until = async (view: View, what: string, done: () => boolean) => {
  const deadline = Date.now() + 8000;
  while (!done() && Date.now() < deadline) {
    await settle(view, 10);
    last = view.captureCharFrame();
  }
  if (!done()) {
    console.log(`TIMEOUT ${what} parent=${parentRequests} child=${childRequests} ${JSON.stringify(Object.fromEntries(sessionsSeen))}`);
    writeFileSync(`${base}/timeout-frame.txt`, mask(last));
    process.exit(3);
  }
};
const render = async (app: { submitPrompt: (p: string, o: unknown) => Promise<unknown>; readSubagents: (i?: unknown) => Promise<unknown>; readSubagentTranscript: (id: string) => Promise<unknown> }) => {
  const options = {
    initialMode: "build",
    noColor: true,
    stderr: process.stderr,
    stdin: process.stdin,
    stdout: process.stdout,
    workspaceDirectory: project,
    getMainSessionId: () => sessionId,
    readSubagents: (input?: unknown) => app.readSubagents(input),
    readSubagentTranscript: (id: string) => app.readSubagentTranscript(id),
    subscribeSessionEvents: (sink: (event: unknown) => void) => {
      sinks.add(sink);
      return () => sinks.delete(sink);
    },
    setMode: async (mode: string) => ({ mode }),
    submitPrompt: async (prompt: string | { text: string }, opts: { onEvent?: (e: unknown) => void; requestPermission?: typeof tuiRequestPermission; abortSignal?: AbortSignal }) => {
      tuiRequestPermission = opts.requestPermission;
      return app.submitPrompt(typeof prompt === "string" ? prompt : prompt.text, { onEvent: opts.onEvent, abortSignal: opts.abortSignal });
    },
  };
  let view!: View;
  await act(async () => {
    view = await testRender(
      React.createElement(TuiApp, { copySelection: async () => ({ kind: "empty" }), hasCopyableSelection: () => false, onExit: () => undefined, options }),
      { height: 34, width: 130, kittyKeyboard: true, otherModifiersMode: true },
    );
    await view.renderOnce();
  });
  return view;
};
const directory = async (app: { readSubagents: () => Promise<{ running: unknown[]; ended: { total: number; items: unknown[] } }> }, label: string) => {
  const d = await app.readSubagents();
  out(`D.${label}`, JSON.parse(mask(JSON.stringify({ running: d.running, ended: d.ended }))));
};

// ---- A: a running child, opened from the sidebar ----
const a = await makeApp(false);
const view = await render(a);
await act(async () => {
  await view.mockInput.typeText("Use an agent.");
});
await act(async () => {
  view.mockInput.pressEnter();
});
await until(view, "the child's first request", () => childRequests === 1);
await settle(view);
await directory(a, "running");
await frame(view, "A1.sidebar-running");
// The sidebar's row (the transcript's Agent row also names the description).
const ROW = `${String.fromCodePoint(0xb7)} Inspect notes`;
const [rx, ry] = find(ROW);
await act(async () => {
  await view.mockMouse.click(rx, ry);
});
await settle(view);
await frame(view, "A2.view-running");
await act(async () => {
  await view.mockInput.typeText("typed while open");
});
await settle(view);
await frame(view, "A3.view-typed");
// The child's command asks: the approval of the main panel while the view is open.
gates.first.open();
await until(view, "the approval", () => tuiRequestPermission !== undefined && last.includes("Main conversation needs"));
await frame(view, "A4.view-approval");
await act(async () => {
  view.mockInput.pressEscape();
});
await settle(view);
await frame(view, "A5.main-approval");
// Allow once (the first option; the panel opens on Deny), then back into the view.
for (const key of ["up", "up", "enter"]) {
  await act(async () => {
    if (key === "enter") view.mockInput.pressEnter();
    else view.mockInput.pressArrow("up");
  });
  await settle(view, 50);
}
await settle(view, 300);
await frame(view, "A6.main-after-allow");
const [bx, by] = find(ROW);
await act(async () => {
  await view.mockMouse.click(bx, by);
});
await settle(view, 300);
await frame(view, "A7.view-after-tool");
// ---- B: the child ends while the view is open ----
gates.second.open();
await until(view, "the turn's end", () => parentRequests >= 2);
out("parentRequests", parentRequests);
await settle(view, 400);
await directory(a, "ended");
await frame(view, "B1.view-ended");
// Leave by the back row.
const [kx, ky] = find("Main conversation");
await act(async () => {
  await view.mockMouse.click(kx, ky);
});
await settle(view);
await frame(view, "B2.main-after-back-click");
out("made", existsSync(`${project}/made-by-child`));
out("events", Object.fromEntries(sessionsSeen));
await act(async () => {
  view.renderer.destroy();
});
await (a as { close?: () => Promise<void> }).close?.();

// ---- R: a new run of the same session (resume): the saved child ----
sinks.clear();
const b = await makeApp(true);
const reopened = await render(b);
await settle(reopened, 400);
await directory(b, "reopened");
await frame(reopened, "R1.sidebar-reopened");
const [ex, ey] = find("Ended (1)");
await act(async () => {
  await reopened.mockMouse.click(ex, ey);
});
await settle(reopened);
await frame(reopened, "R2.sidebar-ended-open");
const [cx, cy] = find(ROW);
await act(async () => {
  await reopened.mockMouse.click(cx, cy);
});
await settle(reopened, 300);
await frame(reopened, "R3.view-reopened");
await act(async () => {
  reopened.mockInput.pressEscape();
});
await settle(reopened);
await frame(reopened, "R4.main-after-escape");
await act(async () => {
  reopened.renderer.destroy();
});
await (b as { close?: () => Promise<void> }).close?.();
clearTimeout(watchdog);
console.log("DONE");
process.exit(0);
