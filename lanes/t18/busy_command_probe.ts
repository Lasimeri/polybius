// Lane t18 run 19, item 1: what the original does with a slash command typed while a turn runs,
// and which mode `/mode <text>` and Enter choose. The whole interface (`TuiApp`) under its test
// renderer, on the command line's own prompt handler (`createTuiSubmitPrompt`) and the assembled
// application with a scripted model. The first response of a turn streams "Working." and waits
// for the probe, then calls Bash (`echo ran`); the second says "Done.".
//   BUSY <case>: the commands typed during the turn. `sent`: what reached `sendInput` and its
//     answer; `submitted`: what reached `submitPrompt`; `mode`: before, after typing, after the
//     turn; `during`, `after`: the screen; `requests`: the user texts of every model request,
//     the last one being the prompt "After." sent when the turn is over; `served`: the model
//     (and the reasoning level, where the request holds one) each of them went to.
//   IDLE <text>: the text typed at rest and Enter; what was submitted and the mode after it.
// Written to busy_command_probe.out (ASCII, \u escapes), no machine path in it.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/busy_command_probe.ts
// With an argument out=PATH the record is written there instead, to be compared first
// (compare_records.ts); any other argument names a case to record alone.
import "./home_guard.ts";
import { useWebWorker, waiting } from "./highlighter.ts";
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
type Any = any;
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t18/scratch");
const base = `${process.cwd().replace(/\/Rust-Port$/, "")}/target/t18/probe-scratch/busy-command`;
const project = `${base}/project`;
mkdirSync(project, { recursive: true });
process.chdir(project);
const React = (await import(`${ROOT}/node_modules/react/index.js`)).default;
const { act } = React as Any;
const { testRender } = await import(`${ROOT}/node_modules/@mbears/opentui-react/test-utils.js`);
const { TuiApp } = await import(`${R}/tui/src/app.tsx`);
const { createTuiSubmitPrompt } = await import(`${R}/cli/src/tui-prompt-handler.ts`);
const { createCliModeState } = await import(`${R}/cli/src/tui-command-state.ts`);
const { loadInitialTuiSessionMetadata } = await import(`${R}/cli/src/tui-command-data.ts`);
const { listSlashCommandSuggestions } = await import(`${R}/cli/src/command-center/slash-commands.ts`);
const { createRegistryBackedTestApp, createTestProviderRegistry } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;
useWebWorker();

const plain = (text: string) => text.replaceAll(base, "SCRATCH").replaceAll(process.env.HOME!, "HOME");
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const textOf = (content: Any): string =>
  typeof content === "string" ? content : Array.isArray(content) ? content.map((part: Any) => part.text ?? `[${part.type}]`).join(" | ") : "";
const lines: string[] = [];
const failures: string[] = [];

async function session() {
  const requests: string[][] = [];
  let open: () => void = () => {};
  let gate: Promise<void> | undefined;
  const served: string[] = [];
  async function* streamText(request: Any, execution: Any) {
    const level = JSON.stringify(request).match(/"(?:reasoningLevel|effort|thoughtLevel)":"([^"]*)"/)?.[1];
    served.push(`${execution.modelId}${level ? ` ${level}` : ""}`);
    const users = (request.messages ?? []).filter((m: Any) => m.role === "user").map((m: Any) => textOf(m.content));
    requests.push(users.filter((t: string) => !t.startsWith("<")).map((t: string) => plain(t).slice(-80)));
    const waiting = gate;
    gate = undefined;
    yield { type: "start" };
    if (waiting) {
      yield { id: "t", type: "text_start" };
      yield { id: "t", text: "Working.", type: "text_delta" };
      await waiting;
      yield { id: "t", type: "text_end" };
      yield { type: "tool_call", toolCall: { id: "call_1", name: "Bash", input: { command: "echo ran", description: "Run it" } } };
      yield { finishReason: "tool-calls", type: "finish", usage };
      return;
    }
    yield { id: "t", type: "text_start" };
    yield { id: "t", text: "Done.", type: "text_delta" };
    yield { id: "t", type: "text_end" };
    yield { finishReason: "stop", type: "finish", usage };
  }
  const registry = createTestProviderRegistry([{ providerId: "zai", modelId: "glm-4.6" }, { providerId: "zai", modelId: "other-1" }]);
  let app: Any;
  const handler: Any = createTuiSubmitPrompt(
    {
      env: {},
      cwd: () => project,
      skipUserConfig: true,
      loadDotenv: () => ({ keys: [], loaded: false, path: "" }),
      createZCodeApp: async (options: Any) => {
        app = await createRegistryBackedTestApp({
          ...options,
          providerRegistry: registry,
          modelExecutor: { generateText: async () => ({ text: "Summary.", finishReason: "stop", usage }) as Any, streamText },
          runtimeConfig: { ...options.runtimeConfig, titleGeneration: { enabled: false } },
        });
        return app;
      },
      startProcessProviderRegistryRuntime: async () => ({ runtime: { registryService: registry }, dispose() {} }),
    } as Any,
    createCliModeState(),
    "test",
  );
  await handler.setMode("build");
  const metadata: Any = await loadInitialTuiSessionMetadata(handler);
  await handler.setMode("build");
  const sent: Any[] = [];
  const submitted: string[] = [];
  const textIn = (input: Any) => (typeof input === "string" ? input : input.text);
  const submitPrompt = async (input: Any, options: Any) => {
    submitted.push(textIn(input));
    return await handler(input, options);
  };
  const sendInput = async (input: Any, options: Any) => {
    const entry: Any = { text: textIn(input) };
    sent.push(entry);
    try {
      const result = await handler.sendInput(input, options);
      entry.kind = result.kind;
      if (result.queueLength !== undefined) entry.queueLength = result.queueLength;
      if (result.result?.response !== undefined) entry.response = plain(String(result.result.response)).slice(0, 200);
      if (result.result?.selection) entry.selection = result.result.selection.kind ?? true;
      return result;
    } catch (error) {
      entry.error = plain(String(error));
      throw error;
    }
  };
  let exited = false;
  let view: Any;
  await act(async () => {
    view = await testRender(
      React.createElement(TuiApp, {
        copySelection: async () => ({ kind: "empty" }),
        hasCopyableSelection: () => false,
        onExit: () => { exited = true; },
        options: {
          initialMode: "build", locale: "en-US", noColor: true, stderr: process.stderr, stdin: process.stdin, stdout: process.stdout,
          workspaceDirectory: "/p", initialModel: metadata.model, initialThoughtLevel: metadata.thoughtLevel,
          modelOptions: metadata.modelOptions, effortOptions: metadata.effortOptions,
          slashCommands: listSlashCommandSuggestions(undefined, {}),
          listModelOptions: handler.listModelOptions, getMainSessionId: handler.getMainSessionId,
          subscribeSessionEvents: handler.subscribeSessionEvents,
          setMode: handler.setMode, submitPrompt, sendInput,
        },
      }),
      { height: 34, width: 100, kittyKeyboard: true, otherModifiersMode: true },
    );
    await view.renderOnce();
  });
  // The time given, and on until the highlighter owed no answer after two paints in a row.
  const settle = async (ms: number) => {
    for (let i = 0, quiet = 0; i < ms / 20 || quiet < 2; i++) {
      if (i > ms / 20 + 600) throw new Error("the highlighter does not answer");
      await act(async () => {
        await sleep(20);
        await view.renderOnce();
      });
      quiet = waiting() === 0 ? quiet + 1 : 0;
    }
  };
  const until = async (test: () => boolean, what: string) => {
    for (let i = 0; i < 400 && !test(); i++) await settle(20);
    if (!test()) failures.push(what);
  };
  const enter = async (text: string) => {
    await act(async () => { await view.mockInput.typeText(text); });
    await settle(80);
    await act(async () => { view.mockInput.pressEnter(); });
    await settle(160);
  };
  // The spinner's glyph depends on the clock: it stands as SPIN.
  const frame = () => plain(view.captureCharFrame()).replace(/[\u2800-\u28ff](?= esc to interrupt)/g, "SPIN").split("\n").map((row: string) => row.trimEnd()).filter(Boolean);
  const mode = () => `${app?.getMode?.() ?? "?"}${app?.runtime?.getPlanEnabled?.() ? "+plan" : ""}`;
  return {
    requests, served, sent, submitted, settle, until, enter, frame, mode,
    exited: () => exited,
    hold: () => { gate = new Promise<void>((done) => (open = done)); },
    release: () => open(),
    close: async () => {
      await act(async () => view.renderer.destroy());
      await handler.close?.();
    },
  };
}

const busy: [string, string[]][] = [
  ["mode", ["/mode yolo"]],
  ["model", ["/model zai/other-1"]],
  ["effort", ["/effort high"]],
  ["compact", ["/compact"]],
  ["compact-text", ["/compact keep the names"]],
  ["unknown", ["/nope at all"]],
  ["help", ["/help"]],
  ["new", ["/new"]],
  ["mcp", ["/mcp"]],
  ["exit", ["/exit"]],
  ["locale", ["/locale zh-CN"]],
  ["three", ["/mode yolo", "Plain words.", "/compact"]],
  ["model-after-queued", ["/mode yolo", "/effort high"]],
];
const target = process.argv.find((one) => one.startsWith("out="))?.slice(4);
const wanted = process.argv.slice(2).filter((one) => !one.startsWith("out="));
for (const [label, commands] of busy) {
  if (wanted.length && !wanted.includes(label)) continue;
  const s = await session();
  s.hold();
  const before = s.mode();
  await s.enter("Go.");
  await s.until(() => s.requests.length === 1, `${label}: no first request`);
  for (const command of commands) await s.enter(command);
  const during = s.frame();
  const middle = s.mode();
  s.release();
  await s.until(() => s.requests.length >= 2, `${label}: no second request`);
  await s.settle(1500);
  const after = s.frame();
  const end = s.mode();
  const count = s.requests.length;
  if (!s.exited()) await s.enter("After.");
  await s.settle(600);
  lines.push(`BUSY\t${label}\t${JSON.stringify({ commands, sent: s.sent, submitted: s.submitted, mode: [before, middle, end], exited: s.exited(), requestsAtEnd: count, requests: s.requests, served: s.served, during, after, last: s.frame() })}`);
  await s.close();
}
for (const text of ["/mode build", "/mode edit", "/mode plan", "/mode guarded", "/mode yolo", "/mode auto", "/mode read", "/mode zzz", "/mode"]) {
  if (wanted.length && !wanted.includes("idle")) continue;
  const s = await session();
  await act(async () => {});
  const shown: string[] = [];
  await s.enter(text);
  shown.push(...s.frame());
  await s.settle(200);
  lines.push(`IDLE\t${text}\t${JSON.stringify({ submitted: s.submitted, mode: s.mode(), frame: shown })}`);
  await s.close();
}
writeFileSync(target ?? `${scratch}../busy_command_probe${wanted.length ? ".part" : ""}.out`, `${lines.join("\n")}\n`.replace(/[^\t\n\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`));
console.log(`busy_command_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/")).length}, failures ${JSON.stringify(failures)}`);
process.exit(0);
