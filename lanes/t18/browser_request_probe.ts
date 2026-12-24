// Lane t18: rows of the original's adapters/src/browser/{descriptor,request}.ts. No browser, no
// network: pure functions and promises alone. One JSON object per line, ASCII.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/browser_request_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";

const source = `${import.meta.dir}/../../../ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/browser`;
const { createManagedCdpDescriptor } = await import(`${source}/descriptor.ts`);
const { abortError, classifyError, hasSideEffects, raceWithAbort } = await import(`${source}/request.ts`);

const lines: string[] = [];
const row = (kind: string, fields: Record<string, unknown>) =>
  lines.push(
    JSON.stringify({ kind, ...fields }).replace(
      /[\u007f-\uffff]/g,
      (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
    ),
  );

row("descriptor", { id: "cdp:a", generation: 1, value: createManagedCdpDescriptor("cdp:a", 1) });
row("descriptor", { id: "", generation: 7, value: createManagedCdpDescriptor("", 7) });

const tab = { tabId: "t" };
const point = { x: 1, y: 2 };
const commands: Record<string, unknown>[] = [
  { method: "navigate", url: "http://127.0.0.1/" },
  { method: "back" },
  { method: "forward" },
  { method: "reload" },
  { method: "snapshot" },
  { method: "click", ref: "e1" },
  { method: "fill", ref: "e1", value: "v" },
  { method: "type", text: "v" },
  { method: "press", key: "a" },
  { method: "cuaKeypress", keys: ["a"] },
  { method: "scroll" },
  { method: "cuaScroll", ...point, scrollX: 0, scrollY: 1 },
  { method: "domCuaScroll", scrollX: 0, scrollY: 1 },
  { method: "hover", ref: "e1" },
  { method: "select", ref: "e1", values: ["v"] },
  { method: "check", ref: "e1" },
  { method: "drag", from: point, to: point },
  { method: "cuaDrag", path: [point] },
  { method: "screenshot" },
  { method: "getState" },
  { method: "elementInfo", ...point },
  { method: "evaluate", expression: "1" },
  { method: "getDialog" },
  { method: "handleDialog", accept: true },
  { method: "waitFor", text: "v" },
  { method: "playwrightWaitForTimeout", timeoutMs: 1 },
  { method: "capabilities" },
  { method: "browserVisibilityGet" },
  { method: "browserVisibilitySet", visible: true },
  { method: "browserViewportSet", width: 800, height: 600 },
  { method: "browserViewportReset" },
  { method: "recordingStart", options: {} },
  { method: "recordingStatus", recordingId: "r" },
  { method: "recordingCancel", recordingId: "r" },
  { method: "activateTab", ...tab },
  { method: "newTab" },
  { method: "listUserTabs" },
  { method: "claimTab", ...tab },
  { method: "finalizeTabs", keep: [] },
  { method: "markDeliverable", ...tab },
  { method: "markHandoff", ...tab },
  { method: "nameSession", name: "n" },
  { method: "finalize" },
  { method: "turnEnded", sessionId: "s", turnId: "u" },
  { method: "closeSession", sessionId: "s" },
  { method: "cancelRequest", requestId: "q" },
  { method: "close" },
  { method: "list" },
];
const operations = [
  "allTextContents", "click", "count", "dblclick", "downloadMedia", "evaluate", "fill", "getAttribute",
  "innerText", "isEnabled", "isVisible", "press", "selectOption", "setChecked", "textContent", "waitFor",
];
const actions: Record<string, unknown>[] = [
  { name: "domSnapshot" },
  { name: "elementInfo", ...point },
  { name: "elementScreenshot", ...point },
  { name: "evaluate", expression: "1", expressionKind: "string" },
  { name: "waitForLoadState" },
  { name: "waitForURL", url: "http://127.0.0.1/" },
  { name: "waitForEvent", event: "download" },
  { name: "downloadPath", downloadId: "d" },
  { name: "fileChooserSetFiles", fileChooserId: "f", files: ["a"] },
  ...operations.map((operation) => ({ name: "locator", selector: "a", operation })),
];
for (const action of actions) commands.push({ method: "playwright", action });
for (const command of commands) row("sideEffects", { command, value: hasSideEffects(command) });

const named = (name: string, message: string) => Object.assign(new Error(message), { name });
const errors: [string, string][] = [
  ["AbortError", "x"],
  ["AbortError", "the page is closed"],
  ["TimeoutError", "x"],
  ["TimeoutError", "backend unavailable"],
  ["Error", "Browser tab 't' is unavailable"],
  ["Error", "Target page, context or browser has been CLOSED"],
  ["Error", "Disconnected"],
  ["Error", "enclosed"],
  ["Error", "it was clo\u017fed"],
  ["Error", "close"],
  ["Error", ""],
  ["TypeError", "socket disconnected"],
  ["aborterror", "x"],
];
for (const [name, message] of errors) {
  row("classify", { name, message, value: classifyError(named(name, message)) });
}
row("classifyValue", { given: "closed", value: classifyError("closed") });
row("classifyValue", { given: { name: "AbortError" }, value: classifyError({ name: "AbortError" }) });

const shown = (error: unknown) =>
  error instanceof Error ? { error: { name: error.name, message: error.message } } : { thrown: error };
row("abortError", { ...shown(abortError()), value: classifyError(abortError()) });

// What a race ends with. `steps` run one after the other, each after the earlier ones have settled.
type Step = "abort" | "resolve" | "reject";
async function race(before: Step[], after: Step[]) {
  const controller = new AbortController();
  let resolve!: (value: string) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<string>((yes, no) => ([resolve, reject] = [yes, no]));
  promise.catch(() => undefined);
  const run = async (step: Step) => {
    if (step === "abort") controller.abort(new Error("the reason of the caller"));
    else if (step === "resolve") resolve("value");
    else reject(named("TimeoutError", "late"));
    await new Promise((done) => setTimeout(done, 2));
  };
  for (const step of before) await run(step);
  const outcome = raceWithAbort(promise, controller.signal).then(
    (value: string) => ({ value }),
    (error: unknown) => shown(error),
  );
  await new Promise((done) => setTimeout(done, 2));
  for (const step of after) await run(step);
  row("race", { before, after, outcome: await outcome });
}
await race(["resolve"], []);
await race(["reject"], []);
await race(["abort"], ["resolve"]);
await race(["resolve", "abort"], []);
await race(["resolve"], ["abort"]);
await race([], ["resolve"]);
await race([], ["reject"]);
await race([], ["abort"]);
await race([], ["abort", "resolve"]);
await race([], ["resolve", "abort"]);

writeFileSync(`${import.meta.dir}/browser_request_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_request_probe: ${lines.length} lines`);
