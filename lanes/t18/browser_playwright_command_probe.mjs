// Lane t18: rows of the original's adapters/src/browser/playwright-command.ts, from its compiled form
// (dist) under node with a scripted library (browser_script.mjs). No browser, no network. What the
// functions for the page do in a web page is not recorded; their texts are (the row "texts").
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/browser_playwright_command_probe.mjs
import { writeFileSync } from "node:fs";
import { asLine, guard, scriptedLibrary } from "./browser_script.mjs";

const { here, adapter } = guard("browser_playwright_command_probe");
const { evaluatePage, executeManagedPlaywrightAction } = await import(`${adapter}/playwright-command.js`);
const lines = [];
const texts = [];

const throws = (message, name) => [{ throws: { message, ...(name ? { name } : {}) } }];
const value = (it) => [{ value: it }];
const nothing = [{}];
const base = {
  "page.locator": [{ object: "locator" }],
  "page.context": [{ object: "context" }],
  "context.newCDPSession": [{ object: "client" }],
  "client.send": value({ result: { type: "number", value: 7 } }),
  "client.detach": nothing,
  "page.evaluate": value(2),
  "page.screenshot": [{ bytes: "a picture" }],
  "page.waitForLoadState": nothing,
  "page.waitForURL": nothing,
  "locator.ariaSnapshot": value("- document"),
  "locator.allTextContents": value(["a", "", "\u00fc"]),
  "locator.count": value(3),
  "locator.getAttribute": value("x"),
  "locator.innerText": value("inner"),
  "locator.isEnabled": value(false),
  "locator.isVisible": value(true),
  "locator.textContent": value("text"),
  "locator.selectOption": value(["b"]),
  ...Object.fromEntries(["click", "dblclick", "pressSequentially", "fill", "press", "setChecked", "waitFor"].map((it) => [`locator.${it}`, nothing])),
};

async function run(kind, fields, script, work) {
  const library = scriptedLibrary({ ...base, ...script }, texts);
  let outcome;
  try {
    outcome = { value: (await work(library.object("page"))) ?? null };
  } catch (error) {
    outcome = { error: { name: error.name, message: error.message } };
  }
  const used = new Set(library.log.map((one) => one.call));
  const kept = Object.fromEntries(Object.entries({ ...base, ...script }).filter(([key]) => used.has(key)));
  lines.push(asLine({ kind, ...fields, script: kept, ...outcome, log: library.log }));
}
const action = (it, script = {}) => run("action", { action: it }, script, (page) => executeManagedPlaywrightAction(page, it));
const locator = (operation, more = {}, script = {}) => action({ name: "locator", selector: "css=#a >> nth=0", operation, ...more }, script);

await action({ name: "domSnapshot" });
await action({ name: "domSnapshot" }, { "locator.ariaSnapshot": throws("Timeout 3000ms exceeded.", "TimeoutError") });

for (const more of [{}, { includeNonInteractable: true }, { includeNonInteractable: false }]) {
  await action({ name: "elementInfo", x: 1.5, y: -2, ...more }, { "page.evaluate": value([{ tagName: "a", role: null }]) });
  await action({ name: "elementScreenshot", x: 1.5, y: 20, ...more });
}
await action({ name: "elementInfo", x: 0, y: 0 }, { "page.evaluate": throws("no page") });
await action({ name: "elementScreenshot", x: 0, y: 0 }, { "page.evaluate": value(0) });
await action({ name: "elementScreenshot", x: 0, y: 0 }, { "page.evaluate": throws("no page") });
await action({ name: "elementScreenshot", x: 0, y: 0 }, { "page.screenshot": throws("no picture", "TimeoutError") });
await action({ name: "elementScreenshot", x: 0, y: 0 }, { "page.evaluate": [{ value: 1 }, ...throws("not removed")] });

const args = [undefined, null, 0, -1.5, "a\"b", "\u2028", true, [], [1, null], { b: 1, 2: 3, a: { c: [] } }];
for (const expressionKind of ["string", "function"]) {
  for (const arg of args) {
    await action({ name: "evaluate", expression: "(x) => x", expressionKind, ...(arg === undefined ? {} : { arg }) });
  }
}
const evaluate = { name: "evaluate", expression: "1", expressionKind: "string" };
const raws = [
  {}, { result: {} }, { result: { value: null } }, { result: { value: false } }, { result: { value: { a: [1] } } }, { result: null },
  { exceptionDetails: {} }, { exceptionDetails: { text: "Uncaught" } }, { exceptionDetails: { text: "Uncaught", exception: {} } },
  { exceptionDetails: { text: "Uncaught", exception: { description: "Error: x\n    at y" } }, result: { value: 1 } }, { exceptionDetails: { text: "", exception: { description: "" } } },
  { exceptionDetails: { exception: null, text: null } }, { exceptionDetails: null, result: { value: 2 } },
];
for (const raw of raws) await action(evaluate, { "client.send": value(raw) });
await action(evaluate, { "client.send": throws("Target closed", "TargetClosedError") });
await action(evaluate, { "client.detach": throws("not detached") });
await action(evaluate, { "client.send": throws("first"), "client.detach": throws("second") });
await action(evaluate, { "context.newCDPSession": throws("no session") });
for (const timeoutMs of [-5, 0, 1, 250, 2999, 3000, 3001, 60000]) {
  await action({ ...evaluate, timeoutMs });
  await locator("innerText", { timeoutMs });
}
await run("evaluate", { expression: "f", expressionKind: "function", arg: { a: 1 }, budgetMs: 12345 }, {}, (page) => evaluatePage(page, "f", "function", { a: 1 }, 12345));

for (const state of [undefined, "load", "domcontentloaded", "networkidle"]) {
  await action({ name: "waitForLoadState", ...(state ? { state } : {}) });
}
await action({ name: "waitForLoadState", timeoutMs: 40 }, { "page.waitForLoadState": throws("Timeout 40ms exceeded.", "TimeoutError") });
for (const waitUntil of [undefined, "load", "domcontentloaded", "networkidle", "commit"]) {
  await action({ name: "waitForURL", url: "**/a", ...(waitUntil ? { waitUntil } : {}), timeoutMs: 9000 });
}
await action({ name: "waitForEvent", event: "download" });
await action({ name: "downloadPath", downloadId: "1" });
await action({ name: "fileChooserSetFiles", fileChooserId: "1", files: ["a"] });

for (const operation of ["allTextContents", "count", "getAttribute", "innerText", "isEnabled", "isVisible", "textContent", "click", "dblclick", "fill", "press", "selectOption", "setChecked", "waitFor", "downloadMedia", "evaluate"]) {
  await locator(operation);
}
await locator("getAttribute", { attribute: "href" }, { "locator.getAttribute": value(null) });
await locator("textContent", {}, { "locator.textContent": value(null) });
await locator("innerText", {}, { "locator.innerText": value("") });
await locator("count", {}, { "locator.count": value(0) });
await locator("count", {}, { "page.locator": throws("Unknown engine") });
for (const operation of ["click", "dblclick"]) {
  await locator(operation, { button: "right", force: true, modifiers: ["Alt", "Control", "ControlOrMeta", "Meta", "Shift"], timeoutMs: 77 });
  await locator(operation, { force: false, modifiers: [] }, { [`locator.${operation}`]: throws("strict mode violation") });
}
for (const it of [null, "", "t\u00e4xt", 0, -1.5, 1e21, true, [], [1, [2, null], "x"], {}, { a: 1 }]) {
  await locator("fill", { value: it });
  await locator("press", { value: it });
}
await locator("fill", { value: "slow", replace: false, timeoutMs: 5 });
await locator("fill", { value: "fast", replace: true });
await locator("fill", { replace: false });
await locator("selectOption", { selections: [{ index: 0 }, { index: 2, label: "l", value: "v" }, { label: "", value: "v" }, { label: "l" }, { value: "v" }, { value: "" }, {}] });
await locator("selectOption", { selections: [] });
await locator("setChecked", { checked: false, force: true });
await locator("setChecked", { checked: true });
for (const state of ["attached", "detached", "visible", "hidden"]) await locator("waitFor", { state });
lines.unshift(asLine({ kind: "texts", texts }));

writeFileSync(`${here}/browser_playwright_command_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_playwright_command_probe: ${lines.length} lines, ${texts.length} texts`);
