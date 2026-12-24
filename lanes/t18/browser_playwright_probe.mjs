// Lane t18: rows of the original's core/src/browser-client/playwright.ts, from its compiled form (dist)
// under node. No browser, no network. A `run` that a script answers stands for the transport.
//
// kind "members": what the original's own wrapper shows of each class.
// kind "calls": a chain of steps, each a method of an earlier object with its arguments; each step
//   records what it gave (an object with its class and its private fields, a value, or an error) and
//   the commands that went out.
// kind "seen": what the MODEL sees when its values have a wrong type or an unknown key: the client over
//   the original's adapter (adapters/src/browser/index.ts) and the scripted library, which takes
//   everything. The real library checks its options itself; that is not in these rows.
//
// A value that JSON has not: { $undefined }, { $number: "NaN" }, { $regexp: [source, flags] },
// { $function: text }, { $object: index of the step that made it }.
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/browser_playwright_probe.mjs
import { writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { runInNewContext } from "node:vm";
import { asLine, guard, scriptedLibrary } from "./browser_script.mjs";

const { here, adapter } = guard("browser_playwright_probe");
const client = await import(resolve(adapter, "../../../core/dist/browser-client/playwright.js"));
const { createManagedCdpBrowserRuntime } = await import(`${adapter}/index.js`);
const lines = [];

const undef = { $undefined: true };
const number = (text) => ({ $number: text });
const regexp = (source, flags = "") => ({ $regexp: [source, flags] });
const func = (text) => ({ $function: text });
const made = (index) => ({ $object: index });
const step = (on, method, ...args) => ({ on, method, args });
const api = (method, ...args) => step("api", method, ...args);

// Every RegExp comes from another realm, as the model's do.
const decode = (value, objects) => {
  if (value === null || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map((one) => decode(one, objects));
  if ("$undefined" in value) return undefined;
  if ("$number" in value) return Number(value.$number);
  if ("$regexp" in value) return runInNewContext("new RegExp(source, flags)", { source: value.$regexp[0], flags: value.$regexp[1] });
  if ("$function" in value) return runInNewContext(`(${value.$function})`);
  if ("$object" in value) return objects[value.$object];
  return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, decode(one, objects)]));
};
const encode = (value) => {
  if (value === undefined) return undef;
  if (typeof value === "number" && !Number.isFinite(value)) return number(String(value));
  if (typeof value === "function") return func(value.toString());
  if (value === null || typeof value !== "object") return value;
  if (Object.prototype.toString.call(value) === "[object RegExp]") return regexp(value.source, value.flags);
  if (value instanceof Uint8Array) return { $bytes: [...value] };
  if (Array.isArray(value)) return value.map(encode);
  return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, encode(one)]));
};

// The members, by the original's own wrapper.
{
  const run = async () => ({ ok: true, elapsedMs: 0, value: { id: "i" } });
  const page = client.createPlaywrightAPI(run);
  const objects = {
    PlaywrightAPI: [page, client.PlaywrightAPI],
    PlaywrightLocator: [page.locator("a"), client.PlaywrightLocator],
    PlaywrightFrameLocator: [page.frameLocator("a"), client.PlaywrightFrameLocator],
    PlaywrightDownload: [await page.waitForEvent("download"), client.PlaywrightDownload],
    PlaywrightFileChooser: [await page.waitForEvent("filechooser"), client.PlaywrightFileChooser],
  };
  for (const [name, [object, type]] of Object.entries(objects)) {
    const all = [...Object.getOwnPropertyNames(type.prototype), ...Object.keys(new type(run, {}, "x"))].sort();
    lines.push(asLine({ kind: "members", class: name, shown: all.filter((one) => one in object), hidden: all.filter((one) => !(one in object)) }));
  }
}

const good = (more = {}) => ({ ok: true, elapsedMs: 0, ...more });
const bad = (code, message) => ({ ok: false, elapsedMs: 0, error: { code, message } });

async function play(kind, name, steps, run, commands, more = {}) {
  const names = new Map();
  const wrapped = client.configurePlaywrightObjectWrapper(new client.PlaywrightAPI(run), (value, objectName) => {
    names.set(value, objectName);
    return value;
  });
  const objects = [];
  const shown = (value) => {
    if (Array.isArray(value)) return value.map(shown);
    if (!names.has(value)) return encode(value);
    const { selector, frameSelector, downloadId, fileChooserId, multiple } = value;
    return { $class: names.get(value), fields: encode(Object.fromEntries(Object.entries({ selector, frameSelector, downloadId, fileChooserId, multiple }).filter(([, one]) => one !== undefined))) };
  };
  const done = [];
  for (const one of steps) {
    commands.length = 0;
    let outcome;
    try {
      const given = await (one.on === "api" ? wrapped : objects[one.on])[one.method](...one.args.map((arg) => decode(arg, objects)));
      objects.push(given);
      outcome = { value: shown(given) };
    } catch (error) {
      objects.push(undefined);
      outcome = { error: { name: error.name, message: error.message, ...(error.cause ? { cause: error.cause.name } : {}) } };
    }
    done.push({ ...one, commands: [...commands], outcome });
  }
  lines.push(asLine({ kind, name, ...more, steps: done }));
}

/** `answers` are the results of the commands in their order, the last one stays. */
const calls = (name, steps, ...answers) => {
  const commands = [];
  let count = 0;
  const run = async (command) => {
    commands.push(encode(command));
    count += 1;
    return answers[Math.min(count, answers.length) - 1] ?? good();
  };
  return play("calls", name, steps, run, commands, { answers });
};

const L = api("locator", "#a");
const texts = ["Go", 'say "hi"\n\\', "", "\u00e4", regexp("a/b", "gi"), regexp("x"), 7, null, undef, {}];

// What builds a selector.
await calls("locator", [L, api("locator", ""), api("locator", undef), api("locator", null), api("locator", 5), api("locator", { a: 1 }), step(4, "count"), step(5, "count")]);
await calls("frameLocator", [
  api("frameLocator", "iframe"), step(0, "locator", "b"), step(0, "frameLocator", "i2"), step(2, "locator", "c"), step(0, "locator", ""), step(0, "frameLocator", ""),
  api("frameLocator", ""), step(0, "getByRole", "button", { name: "Go", exact: true }), step(0, "getByText", "t"), step(0, "getByLabel", "l"), step(0, "getByPlaceholder", "p"), step(0, "getByTestId", "i"),
]);
for (const method of ["getByText", "getByLabel", "getByPlaceholder"]) {
  await calls(method, [
    ...texts.map((text) => api(method, text)), api(method, "Go", { exact: true }), api(method, "Go", { exact: 1 }), api(method, "Go", { exact: "" }), api(method, "Go", null),
    api(method, "Go", undef), L, step(15, method, "in", { exact: true }),
  ]);
}
await calls("getByTestId", [api("getByTestId", "id"), api("getByTestId", ""), api("getByTestId", 'a"b'), api("getByTestId", 5), api("getByTestId", { a: [1, undef] }), api("getByTestId"), L, step(6, "getByTestId", "x")]);
await calls("getByRole", [
  api("getByRole", "button"), api("getByRole", ""), api("getByRole", 5), ...texts.map((name) => api("getByRole", "b", { name })),
  api("getByRole", "b", { name: "Go", exact: true }), api("getByRole", "b", null), L, step(15, "getByRole", "link", { name: regexp("n", "i") }),
]);
await calls("one of many", [L, step(0, "first"), step(0, "last"), step(0, "nth", 3), step(0, "nth", -1.5), step(0, "nth", number("NaN")), step(0, "nth", 1e21), step(0, "nth", number("-0")), step(0, "nth", "3"), step(0, "nth")]);
await calls("and, or", [
  L, api("locator", 'b"c'), step(0, "and", made(1)), step(0, "or", made(1)), step(0, "and", "b"), step(0, "or", null), step(0, "and", {}), step(0, "or", undef),
]);
await calls("filter", [
  L, api("locator", "b"), step(0, "filter"), step(0, "filter", {}), step(0, "filter", null), step(0, "filter", { hasText: "t", hasNotText: regexp("n"), has: made(1), hasNot: made(1), visible: true }),
  step(0, "filter", { visible: false }), step(0, "filter", { visible: 1 }), step(0, "filter", { visible: null }), step(0, "filter", { has: "b" }), step(0, "filter", { hasNot: null }), step(0, "filter", { hasText: 5 }),
  step(0, "filter", { hasNotText: null }), step(0, "filter", { hasText: undef, unknown: 1 }),
  step(0, "locator", "c", { has: made(1), visible: true }), step(0, "locator", ""), step(0, "locator", "c", null), step(0, "locator", 5),
]);

// What sends a command.
const all = { button: "right", force: true, modifiers: ["Alt"], timeoutMs: 5 };
await calls("click", [
  L, step(0, "click"), step(0, "click", {}), step(0, "click", all), step(0, "dblclick", all), step(0, "click", null), step(0, "click", undef), step(0, "click", "x"), step(0, "click", 5),
  step(0, "click", { timeoutMs: "5", unknown: [1], button: undef }), step(0, "click", { operation: "fill", selector: "other", name: "evaluate" }), step(0, "click", ["a"]),
]);
await calls("a click that fails", [L, step(0, "click"), step(0, "dblclick"), step(0, "count"), step(0, "textContent")], bad("timeout", "Timeout 5ms exceeded."), bad("cancelled", ""), bad("execution_error", "no count"));
await calls("a click that fails without a reason", [L, step(0, "click"), step(0, "isVisible")], { ok: false, elapsedMs: 0 });
for (const method of ["fill", "type", "press"]) {
  await calls(method, [L, step(0, method, "text"), step(0, method, "", { timeoutMs: 9, other: 1 }), step(0, method), step(0, method, null), step(0, method, 5), step(0, method, { a: 1 }), step(0, method, "x", null), step(0, method, "x", 5), step(0, method, "x", { timeoutMs: "9" })]);
  await calls(`${method} fails`, [L, step(0, method, "text")], bad("execution_error", "no"));
}
await calls("setChecked", [
  L, step(0, "setChecked", true), step(0, "setChecked", false, { force: true, timeoutMs: 1, x: 2 }), step(0, "check"), step(0, "uncheck", { force: false }), step(0, "setChecked", 1), step(0, "setChecked"),
  step(0, "check", null), step(0, "check", { checked: false }), step(0, "check", "ab"),
]);
await calls("setChecked fails", [L, step(0, "check"), step(0, "uncheck")], bad("execution_error", "no"));
await calls("waitFor", [L, step(0, "waitFor", { state: "visible" }), step(0, "waitFor", { state: "hidden", timeoutMs: 3, more: null }), step(0, "waitFor"), step(0, "waitFor", {}), step(0, "waitFor", null), step(0, "waitFor", { state: 5 }), step(0, "waitFor", "x")]);
await calls("waitFor fails", [L, step(0, "waitFor", { state: "visible" }), step(0, "waitFor", { state: { a: 1 } })], bad("timeout", "late"));
await calls("selectOption", [
  L, step(0, "selectOption", "a"), step(0, "selectOption", ["a", { label: "b" }, { index: 0, value: "c", more: 1 }], { timeoutMs: 4 }), step(0, "selectOption", []), step(0, "selectOption"), step(0, "selectOption", null),
  step(0, "selectOption", 5), step(0, "selectOption", {}), step(0, "selectOption", { value: 5 }), step(0, "selectOption", { label: null }), step(0, "selectOption", { index: -1 }), step(0, "selectOption", { index: 1.5 }),
  step(0, "selectOption", { index: "1" }), step(0, "selectOption", { value: undef }), step(0, "selectOption", ["a", ["b"]]), step(0, "selectOption", "a", null), step(0, "selectOption", { value: undef, index: 1 }),
]);
await calls("selectOption fails", [L, step(0, "selectOption", "a")], bad("execution_error", "no"));
await calls("the questions", [
  L, step(0, "count"), step(0, "textContent"), step(0, "innerText", { timeoutMs: 1, x: 1 }), step(0, "allTextContents", null), step(0, "allTextContents", {}), step(0, "getAttribute", "href"), step(0, "getAttribute", ""),
  step(0, "getAttribute", 5, { timeoutMs: 2 }), step(0, "isVisible"), step(0, "isEnabled", { timeoutMs: 1 }), step(0, "downloadMedia"), step(0, "downloadMedia", { timeoutMs: 7 }),
], good({ value: 3 }), good({ value: null }), good());
await calls("downloadMedia fails", [L, step(0, "downloadMedia")], bad("execution_error", "no"));
for (const count of [2, 0, "2", null, 1.9, -1]) await calls(`all: ${JSON.stringify(count)}`, [L, step(0, "all")], good({ value: count }));
await calls("all: no value", [L, step(0, "all")], good());
const sources = ["1 + 1", "", func("(a) => a + 1"), func("function named(b) { return b; }"), 5, null, undef, {}];
await calls("evaluate", [
  L, ...sources.map((source) => api("evaluate", source)), ...sources.map((source) => step(0, "evaluate", source)), api("evaluate", "x", { a: [1, null] }, { timeoutMs: 2, x: 1 }), step(0, "evaluate", "x", undef, { timeoutMs: "2" }),
  api("evaluate", "x", null, null), api("evaluate", "x", undef, 5), api("evaluate", "x", func("() => 1")), api("evaluate", "x", number("NaN")), api("evaluate", "x", regexp("r")),
], good({ value: { b: 1 } }));

// The page.
await calls("waitForURL", [
  api("waitForURL", "u"), api("waitForURL", "u", { timeoutMs: 1, waitUntil: "load", x: 1 }), api("waitForURL", ""), api("waitForURL"), api("waitForURL", 5), api("waitForURL", "u", null), api("waitForURL", "u", { url: "v", name: "n" }), api("waitForURL", regexp("u")),
]);
await calls("waitForLoadState", [api("waitForLoadState"), api("waitForLoadState", { state: "load", timeoutMs: 1 }), api("waitForLoadState", "load"), api("waitForLoadState", null), api("waitForLoadState", { state: 5 })]);
await calls("waitForTimeout", [0, 5, -1, 1.5, "5", null, undef, number("Infinity"), 1e21, number("-0")].map((ms) => api("waitForTimeout", ms)));
await calls("waits that fail", [api("waitForURL", "u"), api("waitForLoadState"), api("waitForTimeout", 5), api("waitForEvent", "download"), api("domSnapshot"), api("elementInfo", { x: 1, y: 2 }), api("elementScreenshot", { x: 1, y: 2 }), api("evaluate", "x")], bad("timeout", "late"));
await calls("waitForEvent", [
  api("waitForEvent", "download"), step(0, "path"), step(0, "path", { timeoutMs: 3, x: 1 }), step(0, "path", null), api("waitForEvent", "download", { timeoutMs: 1, x: 2 }), api("waitForEvent", "popup"), api("waitForEvent"), api("waitForEvent", "download", null),
], good({ value: { id: "d1" } }), good({ value: "a path" }), good({ value: null }), good({ value: { id: 5 } }));
await calls("a file chooser", [
  api("waitForEvent", "filechooser"), step(0, "isMultiple"), step(0, "setFiles", "f"), step(0, "setFiles", ["f", "g"], { timeoutMs: 1 }), step(0, "setFiles", []), step(0, "setFiles"), step(0, "setFiles", null), step(0, "setFiles", 5), step(0, "setFiles", "f", null),
], good({ value: { id: "c1", isMultiple: true } }), good());
await calls("a file chooser that fails", [api("waitForEvent", "filechooser"), step(0, "isMultiple"), step(0, "setFiles", "f")], good({ value: { id: "c1" } }), bad("execution_error", "no"));
for (const answer of [good(), good({ value: null }), good({ value: "text" }), good({ value: { isMultiple: "x" } })]) await calls(`an event with ${JSON.stringify(answer.value) ?? "no value"}`, [api("waitForEvent", "filechooser"), step(0, "isMultiple"), api("waitForEvent", "download")], answer);
await calls("expectNavigation", [
  api("expectNavigation", func("async () => 7")), api("expectNavigation", func("() => 'now'"), { url: "u", timeoutMs: 1, waitUntil: "load", x: 1 }), api("expectNavigation", func("() => 1"), { timeoutMs: 2, waitUntil: "networkidle" }), api("expectNavigation", func("() => 1"), { url: "", timeoutMs: undef }),
  api("expectNavigation", func("() => { throw new TypeError('own'); }")), api("expectNavigation", func("async () => { throw new TypeError('own'); }")), api("expectNavigation"), api("expectNavigation", 5), api("expectNavigation", func("() => 1"), null),
]);
await calls("expectNavigation fails", [api("expectNavigation", func("() => 1")), api("expectNavigation", func("async () => { throw new TypeError('own'); }"), { url: "u" })], bad("timeout", "late"));
const points = [{ x: 1, y: 2 }, { x: 1.5, y: 0, includeNonInteractable: true, z: 1 }, { x: "1", y: 2 }, { x: 1 }, { x: number("NaN"), y: 1 }, {}, null, undef];
await calls("elementInfo", points.map((point) => api("elementInfo", point)), good({ value: [] }));
await calls("elementScreenshot", points.map((point) => api("elementScreenshot", point)), good({ image: { base64: "AAEC/w==", mimeType: "image/png" } }));
await calls("a screenshot without its picture", [api("elementScreenshot", { x: 1, y: 2 })], good());
await calls("domSnapshot", [api("domSnapshot"), api("domSnapshot", { x: 1 })], good({ value: "- text" }));

// What the model sees over the original's adapter.
const el = (method, value) => [`el.${method}`, [value === undefined ? {} : { value }]];
const script = {
  "chromium.executablePath": [{ value: process.execPath }],
  "chromium.launch": [{ object: "browser" }],
  "browser.isConnected": [{ value: true }],
  "browser.newContext": [{ object: "context" }],
  "context.pages": [{ list: [{ object: "page" }] }],
  "context.newCDPSession": [{ object: "client" }],
  "page.isClosed": [{ value: false }],
  "page.url": [{ value: "http://127.0.0.1/" }],
  "page.context": [{ object: "context" }],
  "page.locator": [{ object: "el" }],
  "page.waitForURL": [{}],
  "page.waitForLoadState": [{}],
  "page.waitForTimeout": [{}],
  "page.waitForEvent": [{ throws: { message: "no event" } }],
  "client.send": [{ value: { result: { value: 7 } } }],
  "client.detach": [{}],
  "el.first": [{ object: "el" }],
  "el.ariaSnapshot": [{ value: "- text" }],
  ...Object.fromEntries([
    el("click"), el("dblclick"), el("fill"), el("type"), el("pressSequentially"), el("press"), el("selectOption", []), el("setChecked"), el("waitFor"), el("count", 1), el("textContent", "t"), el("innerText", "t"),
    el("getAttribute", null), el("isVisible", true), el("isEnabled", true), el("allTextContents", ["t"]), el("evaluate", 1),
  ]),
};
const seen = async (name, one) => {
  const library = scriptedLibrary(script);
  const runtime = createManagedCdpBrowserRuntime({ platform: "linux", env: {}, loadPlaywright: async () => ({ chromium: library.object("chromium") }) });
  const [{ id, generation }] = await runtime.browserControlPort.list({ sessionId: "a" });
  const commands = [];
  let from = 0;
  const run = async (command) => {
    commands.push(encode(command));
    from = library.log.length;
    return runtime.browserControlPort.execute({ browserId: id, browserGeneration: generation, sessionId: "a", command });
  };
  await play("seen", name, [L, one], run, commands);
  const row = JSON.parse(lines.pop());
  const own = library.log.slice(from).filter((call) => call.call && !/^(browser|chromium|context\.pages|page\.(isClosed|url)$)/.test(call.call));
  lines.push(asLine({ ...row, calls: own.map((call) => [call.call, call.arguments]) }));
};
const wrong = [
  ["click", { timeoutMs: "5" }], ["click", { timeoutMs: null }], ["click", { timeoutMs: {} }], ["click", { button: "side" }], ["click", { button: 5 }], ["click", { modifiers: "Alt" }], ["click", { modifiers: ["Hyper"] }],
  ["click", { modifiers: 5 }], ["click", { force: "yes" }], ["click", { unknown: 1 }], ["click", { delay: 100, position: { x: 1, y: 1 } }], ["click", { operation: "count" }], ["click", { operation: "nothing" }], ["click", { selector: "b" }], ["click", { name: "domSnapshot" }], ["click", { name: "nothing" }],
  ["fill", 5], ["fill", true], ["fill", { a: 1 }], ["type", 5], ["type", ["a", 1]], ["press", 5], ["check", { force: 1 }], ["check", { checked: "no" }], ["waitFor", { state: "nowhere" }], ["waitFor", { state: 5 }], ["waitFor", { state: "visible", timeoutMs: "x" }],
  ["getAttribute", 5], ["getAttribute", { a: 1 }], ["textContent", { timeoutMs: true }], ["selectOption", { value: "a", index: 1, more: 1 }], ["evaluate", "x", undef, { timeoutMs: "2" }], ["click", { timeoutMs: number("NaN") }], ["click", { timeoutMs: 1.5 }], ["click", { timeoutMs: -5 }],
];
for (const [method, ...args] of wrong) await seen(`locator.${method}(${JSON.stringify(args).slice(1, -1)})`, step(0, method, ...args));
for (const [method, ...args] of [
  ["waitForURL", 5], ["waitForURL", "u", { waitUntil: "never" }], ["waitForURL", "u", { waitUntil: 5, timeoutMs: "x" }], ["waitForURL", regexp("u")], ["waitForLoadState", "load"], ["waitForLoadState", { state: "never" }], ["waitForLoadState", { state: 5 }],
  ["locator", 5], ["evaluate", "x", { a: undef }], ["evaluate", func("(a) => a"), number("NaN")],
]) await seen(`${method}(${JSON.stringify(args).slice(1, -1)})`, api(method, ...args));

writeFileSync(`${here}/browser_playwright_probe.out`, `${lines.join("\n")}\n`);
const kinds = lines.map((line) => JSON.parse(line));
const count = (kind) => kinds.filter((row) => row.kind === kind).length;
console.log(`browser_playwright_probe: ${count("members")} classes, ${count("calls")} chains with ${kinds.reduce((sum, row) => sum + (row.kind === "calls" ? row.steps.length : 0), 0)} steps, ${count("seen")} seen, ${lines.filter((line) => line.includes("The script has no")).length} gaps`);
