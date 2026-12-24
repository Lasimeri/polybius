// Lane t18: rows of the original's adapters/src/browser/page-command.ts, from its compiled form (dist)
// under node with a scripted library (browser_script.mjs). No browser, no network. What the functions for
// the page do in a web page is not recorded; their texts are (the row "texts"). A wait is not waited for:
// its row holds the delay that node gives the timer ("delay").
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/browser_page_command_probe.mjs
import { writeFileSync } from "node:fs";
import { asLine, guard, scriptedLibrary } from "./browser_script.mjs";

const { here, adapter } = guard("browser_page_command_probe");
const { executeManagedPageCommand, isAllowedManagedBrowserUrl, readManagedPageState } = await import(`${adapter}/page-command.js`);
const { captureManagedCdpSnapshot } = await import(`${adapter}/snapshot.js`);
const lines = [];
const texts = [];

// node warns of a delay that is too long; that is no part of the record.
process.removeAllListeners("warning");
const realSetTimeout = globalThis.setTimeout;
let delay;
globalThis.setTimeout = (work, wanted) => {
  const timer = realSetTimeout(() => {}, wanted);
  delay = timer._idleTimeout;
  clearTimeout(timer);
  queueMicrotask(work);
  return timer;
};

const throws = (message, name) => ({ throws: { message, ...(name ? { name } : {}) } });
const nothing = {};
const value = (it) => ({ value: it });
const element = (ref, x, y, width, height) => ({ ref, tag: "a", selector: `#${ref}`, xpath: `/${ref}`, rect: { x, y, width, height }, inViewport: true });
const base = {
  "page.evaluateHandle": [{ object: "taken" }],
  "taken.getProperty": [{ object: "snapshot" }, { object: "elements" }, { object: "snapshot" }, { object: "elements" }],
  "snapshot.jsonValue": [value({
    url: "http://127.0.0.1/", title: "t", elements: [element("e1", 10, 20, 30, 40), element("e2", 40, 60, 5.5, 5), element("e3", 0, 0, 100, 100)],
    truncated: false, dom: [], domTruncated: false,
  })],
  "elements.getProperties": [{ entries: [["0", { object: "el1" }], ["1", { object: "el2" }]] }],
  "el1.asElement": [{ object: "el1" }], "el2.asElement": [{ object: "el2" }],
  "el1.evaluate": [value(true)], "el2.evaluate": [value(false)],
  "el1.boundingBox": [value({ x: 10, y: 20, width: 30, height: 41 })],
  "el1.screenshot": [{ bytes: "an element" }],
  "page.screenshot": [{ bytes: "a page" }],
  "page.context": [{ object: "context" }],
  "context.newCDPSession": [{ object: "client" }],
  "client.send": [value({ currentIndex: 1, entries: [{}, {}, {}] })],
  "page.viewportSize": [value({ width: 800, height: 600.5 })],
  "page.evaluate": [value({ scrollX: 3, scrollY: 4 })],
  "page.url": [value("http://127.0.0.1/now")],
  "page.title": [value("Now")],
  "page.goto": [{ object: "response" }], "page.goBack": [value(null)], "page.goForward": [{ object: "response" }], "page.reload": [{ object: "response" }],
  "page.locator": [{ object: "locator" }], "page.getByText": [{ object: "locator" }],
  ...Object.fromEntries([
    "taken.dispose", "snapshot.dispose", "elements.dispose", "el1.dispose", "el2.dispose", "client.detach", "locator.waitFor", "locator.click",
    "el1.scrollIntoViewIfNeeded", "el1.fill", "el1.focus", "el1.press", "el1.selectOption", "el1.setChecked",
    "page.keyboard.down", "page.keyboard.up", "page.keyboard.press", "page.keyboard.type", "page.mouse.click", "page.mouse.move", "page.mouse.down",
    "page.mouse.up", "page.mouse.wheel",
  ].map((key) => [key, [nothing]])),
};

async function run(kind, fields, script, work) {
  const library = scriptedLibrary({ ...base, ...script }, texts);
  const page = library.object("page");
  if (fields.prepare) await captureManagedCdpSnapshot(page);
  delay = undefined;
  let outcome;
  try {
    outcome = { value: await work(page) };
  } catch (error) {
    outcome = { error: { name: error.name, message: error.message } };
  }
  const used = new Set(library.log.map((one) => one.call));
  const kept = Object.fromEntries(Object.entries({ ...base, ...script }).filter(([key]) => used.has(key)));
  lines.push(asLine({ kind, ...fields, ...(delay === undefined ? {} : { delay }), script: kept, ...outcome, log: library.log }));
}
const plain = (method, more = {}, script = {}) => run("command", { command: { method, ...more } }, script, (page) => executeManagedPageCommand(page, { method, ...more }));
const onRef = (method, more = {}, script = {}) => run("command", { prepare: true, command: { method, ...more } }, script, (page) => executeManagedPageCommand(page, { method, ...more }));
const state = (script) => run("state", {}, script, (page) => readManagedPageState(page));

for (const url of [
  "http://127.0.0.1", "https://127.0.0.1:8443/a?b#c", "HTTP://127.0.0.1", " http://127.0.0.1 ", "http:127.0.0.1", "http:/127.0.0.1", "http://", "https://", "http://a b", "http://[::1]/",
  "http://[::1", "http://user:pw@127.0.0.1/", "http://127.0.0.1:99999", "about:blank", "ABOUT:BLANK", "about:BLANK", " about:blank\n", "about:blank#x", "about:blank?x", "about:srcdoc", "about:", "about",
  "", " ", "/a", "//127.0.0.1", "127.0.0.1", "localhost:80", "file:///a", "data:text/html,x", "javascript:alert(1)", "chrome://version", "ftp://127.0.0.1", "ws://127.0.0.1", "blob:http://127.0.0.1/1",
  "view-source:http://127.0.0.1", "ht\ttp://127.0.0.1", "http:\\\\127.0.0.1", "http://\u00fc.test", "mailto:a", "https:",
]) {
  lines.push(asLine({ kind: "url", url, value: isAllowedManagedBrowserUrl(url) }));
}

await state({});
for (const raw of [{}, { currentIndex: 0, entries: [] }, { currentIndex: 0, entries: [{}] }, { currentIndex: 2, entries: [{}, {}, {}] }, { currentIndex: 1 }, { entries: [{}, {}] }, { currentIndex: null, entries: null }]) {
  await state({ "client.send": [value(raw)] });
}
await state({ "page.viewportSize": [value(null)], "page.evaluate": [throws("no context")], "page.title": [throws("no title")] });
await state({ "client.send": [throws("Target closed", "TargetClosedError")], "client.detach": [throws("no detach")] });
await state({ "client.detach": [throws("no detach")] });
await state({ "context.newCDPSession": [throws("no session")] });

await plain("navigate", { url: "http://127.0.0.1/x" });
await plain("navigate", { url: "file:///etc/x" });
await plain("navigate", { url: "not a url" });
await plain("navigate", { url: "http://127.0.0.1/x" }, { "page.goto": [throws("Timeout 30000ms exceeded.", "TimeoutError")] });
await plain("navigate", { url: "about:blank" }, { "page.goto": [value(null)] });
for (const [method, call] of [["back", "goBack"], ["forward", "goForward"], ["reload", "reload"]]) {
  await plain(method);
  await plain(method, {}, { [`page.${call}`]: [throws("net::ERR_ABORTED")] });
}
await plain("getState");

await plain("snapshot");
await plain("snapshot", { maxElements: 5, includeHidden: true });
await plain("screenshot");
await plain("screenshot", { fullPage: true, clip: { x: 1, y: 2.5, width: 3, height: 4 } });
await plain("screenshot", { ref: "", fullPage: false });
await plain("screenshot", {}, { "page.screenshot": [throws("no picture")] });
await onRef("screenshot", { ref: "e1", fullPage: true });
await onRef("screenshot", { ref: "e2" });
await plain("screenshot", { ref: "e1" });

const point = { x: 1.5, y: -2 };
const keys = ["Alt", "ControlOrMeta", "Meta", "Shift", "Control"];
await plain("click", point);
await plain("click", { ...point, button: "middle", doubleClick: true, modifiers: keys });
await plain("click", { ...point, doubleClick: false, modifiers: [] });
await plain("click", { x: 1 });
await plain("click", { y: 1 });
await plain("click", { ref: "", x: 0, y: 0 });
await plain("click", { ref: "e9", ...point });
await onRef("click", { ref: "e1", ...point, modifiers: ["Shift"] });
await onRef("click", { ref: "e2" });
await onRef("click", { ref: "e1" }, { "el1.boundingBox": [value(null)] });
const held = { ...point, modifiers: ["Alt", "Shift", "Meta"] };
await plain("click", held, { "page.keyboard.down": [nothing, throws("no second key")] });
await plain("click", held, { "page.mouse.click": [throws("no click")] });
await plain("click", held, { "page.keyboard.up": [nothing, throws("not released"), nothing] });
await plain("click", held, { "page.mouse.click": [throws("no click")], "page.keyboard.up": [throws("not released")] });

await plain("hover", point);
await plain("hover", { ...point, modifiers: ["ControlOrMeta"] });
await plain("hover");
await onRef("hover", { ref: "e1" });
await onRef("hover", { ref: "e3" });

await onRef("fill", { ref: "e1", value: "t\u00e4xt" });
await onRef("fill", { ref: "e2", value: "x" });
await onRef("fill", { ref: "e1", value: "x" }, { "el1.fill": [throws("not editable")] });
await plain("fill", { ref: "", value: "x" });
await plain("type", { text: "abc" });
await plain("type", { ref: "", text: "" });
await onRef("type", { ref: "e1", text: "abc" });
await onRef("type", { ref: "e2", text: "abc" });
await onRef("type", { ref: "e1", text: "abc" }, { "el1.focus": [throws("no focus")] });
await plain("press", { key: "Enter" });
await plain("press", { key: "Enter", modifiers: ["Control", "Shift"] });
await onRef("press", { ref: "e1", key: "Enter", modifiers: ["Control"] });
await onRef("press", { ref: "e2", key: "Enter" });
for (const list of [[], ["a"], ["ControlOrMeta"], ["ControlOrMeta", "Shift", "k"], ["", "x"]]) await plain("cuaKeypress", { keys: list });
await plain("cuaKeypress", { keys: ["Alt", "Shift", "k"] }, { "page.keyboard.press": [throws("Unknown key: \"k\"")] });
await plain("cuaKeypress", { keys: ["Alt", "Shift", "k"] }, { "page.keyboard.down": [throws("no key")] });
await plain("cuaKeypress", { keys: ["Alt", "Shift", "k"] }, { "page.keyboard.press": [throws("no press")], "page.keyboard.up": [nothing, throws("no up")] });

const scrolled = { "page.evaluate": [nothing] };
await plain("scroll", {}, scrolled);
await plain("scroll", { x: 1.5, y: -300 }, scrolled);
await onRef("scroll", { ref: "e1", y: 5 }, { ...scrolled, "el1.evaluate": [value(true), nothing] });
await onRef("scroll", { ref: "e2" }, scrolled);
await onRef("scroll", { ref: "e1" }, { ...scrolled, "el1.evaluate": [value(true), throws("no scroll")] });
await plain("cuaScroll", { ...point, scrollX: 0, scrollY: 120 });
await plain("cuaScroll", { ...point, scrollX: 0, scrollY: 120, modifiers: ["Shift"] }, { "page.mouse.wheel": [throws("no wheel")] });
const middle = { "page.evaluate": [value({ x: 640, y: 360.5 })] };
await plain("domCuaScroll", { scrollX: 1, scrollY: 2 }, middle);
await plain("domCuaScroll", { nodeId: "", scrollX: 1, scrollY: 2 }, middle);
await plain("domCuaScroll", { nodeId: "e1", scrollX: 1, scrollY: 2 });
await onRef("domCuaScroll", { nodeId: "e1", scrollX: 1, scrollY: 2 });

await onRef("select", { ref: "e1", values: ["a", "b"] });
await onRef("select", { ref: "e1", values: [] });
await onRef("select", { ref: "e2", values: ["a"] });
await onRef("check", { ref: "e1" });
await onRef("check", { ref: "e1", checked: false });
await onRef("check", { ref: "e2", checked: true });

const to = { x: 100, y: 200 };
await plain("drag", { from: point, to });
await plain("drag", { from: point, to, modifiers: ["Alt"] });
await plain("drag", { from: point });
await plain("drag", { to });
await onRef("drag", { fromRef: "e1", to });
await onRef("drag", { from: point, toRef: "e1" });
await onRef("drag", { fromRef: "e2", from: point, to });
await plain("cuaDrag", { path: [] });
await plain("cuaDrag", { path: [], modifiers: ["Alt"] });
await plain("cuaDrag", { path: [point] });
await plain("cuaDrag", { path: [point, to, { x: 0, y: 0 }], modifiers: ["Alt", "Shift"] });
await plain("cuaDrag", { path: [point, to] }, { "page.mouse.move": [throws("no start")] });
await plain("cuaDrag", { path: [point, to, to], modifiers: ["Alt"] }, { "page.mouse.move": [nothing, throws("no move")] });
await plain("cuaDrag", { path: [point, to] }, { "page.mouse.down": [throws("no down")] });
await plain("cuaDrag", { path: [point, to], modifiers: ["Alt"] }, { "page.mouse.move": [nothing, throws("no move")], "page.mouse.up": [throws("no up")] });

for (const at of [{ x: 10, y: 20 }, { x: 40, y: 60 }, { x: 45.5, y: 65 }, { x: 45.6, y: 65 }, { x: 9.9, y: 20 }, { x: 101, y: 5 }, { x: -1, y: 0 }]) await plain("elementInfo", at);
await plain("evaluate", { expression: "1 + 1" }, { "client.send": [value({ result: { value: 2 } })] });
await plain("evaluate", { expression: "x" }, { "client.send": [value({ exceptionDetails: { text: "Uncaught" } })] });
for (const more of [
  { selector: "#a" }, { text: "a" }, { textGone: "a" }, { selector: "#a", text: "b", textGone: "c" }, { selector: "", text: "", textGone: "c" }, { selector: "" }, {},
  { text: "a", timeoutMs: 0 }, { text: "a", timeoutMs: -1 }, { text: "a", timeoutMs: 2999 }, { text: "a", timeoutMs: 60000 },
]) await plain("waitFor", more);
await plain("waitFor", { selector: "#a" }, { "locator.waitFor": [throws("Timeout 3000ms exceeded.", "TimeoutError")] });
await plain("playwright", { action: { name: "locator", selector: "a", operation: "click" } });
await plain("playwright", { action: { name: "downloadPath", downloadId: "1" } });
for (const timeoutMs of [-1, 0, 1, 25, 2147483647, 2147483648, 9007199254740991]) await plain("playwrightWaitForTimeout", { timeoutMs });
for (const method of ["getDialog", "capabilities", "browserVisibilityGet", "recordingStart"]) await plain(method);
await plain("handleDialog", { accept: true });
lines.unshift(asLine({ kind: "texts", texts }));

writeFileSync(`${here}/browser_page_command_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_page_command_probe: ${lines.length} lines, ${texts.length} texts`);
