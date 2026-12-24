// Lane t18: rows of the original's core/src/browser-client/facade.ts, from its compiled form (dist)
// under node. No browser, no network, no file: the documentation root is left out. A script stands for
// the transport; the rows hold what GOES OUT to it, and what each step gives.
//
// kind "calls": a chain of steps on the object that `asRuntimeObject()` gives ("api") or on what an
//   earlier step gave. A step is a method with its arguments, a property (`get`), one of a list
//   (`item`), the question whether a name is visible (`shows`), or `on: "guard"`, which makes the
//   availability guard fail from now on. Each step records its log and its outcome.
//   An object of a class is { $class, fields }, one that an earlier step gave already { $same: step }.
// kind "members": the names that the objects show under three descriptors.
//
// `infos`: the answers of the transport's `list`, `answers`: those of `execute`, by "browser method" or
// "method"; the last one stays. An answer is a result, or { $throws: message }. A command that the
// script does not know stops the probe.
// A value that JSON has not: { $undefined }, { $number }, { $function: text }, { $object: step }.
// A text above 300 units is { $text: [length, its first 60 units] }.
// A step on a name that the policy hides fails with "on[one.method] is not a function", a text of this
// script: the row says that the name is hidden, and nothing of its body.
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/browser_facade_probe.mjs
// With the argument `hidden` it writes browser_facade_hidden_probe.out: the bodies of those members. "api"
// is then the client itself, the browser allows its members by overrides, and a tab comes from
// `createTab`, which puts nothing around the objects of the tab.
import { existsSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { runInNewContext } from "node:vm";
import { asLine, guard } from "./browser_script.mjs";

const { here, adapter } = guard("browser_facade_probe");
const hidden = process.argv[2] === "hidden";
// With the argument `inner` it writes browser_facade_inner_probe.out: members that call a member which the
// policy hides. A proxy without `hideUnknown` does not bind, so the `this` of such a member is the proxy.
// A chain whose name ends in "of the client" runs on the client itself. `inner try` shows the first chain
// and writes nothing.
const inner = process.argv[2] === "inner";
const out = `${here}/browser_facade_${hidden ? "hidden_" : inner ? "inner_" : ""}probe.out`;
// Both records were taken twice: in the first the two kinds of `list` shared one count. `again` as the
// last argument takes a record that exists once more.
if (existsSync(out) && process.argv.at(-1) !== "again") {
  console.error("browser_facade_probe: the record exists and is taken once");
  process.exit(1);
}
const dist = resolve(adapter, "../../../core/dist/browser-client");
const facade = await import(`${dist}/facade.js`);
const playwright = await import(`${dist}/playwright.js`);
const lines = [];
const gaps = [];
// `tab()` of a client without a browser leaves a rejected promise until its first command.
process.on("unhandledRejection", () => {});

const undef = { $undefined: true };
const number = (text) => ({ $number: text });
const func = (text) => ({ $function: text });
const made = (index) => ({ $object: index });
const step = (on, method, ...args) => ({ on, method, args });
const api = (method, ...args) => step("api", method, ...args);
const get = (on, name) => ({ on, get: name });
const item = (on, index) => ({ on, item: index });
const shows = (on, name) => ({ on, shows: name });

const decode = (value, objects) => {
  if (value === null || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map((one) => decode(one, objects));
  if ("$undefined" in value) return undefined;
  if ("$number" in value) return Number(value.$number);
  if ("$function" in value) return runInNewContext(`(${value.$function})`);
  if ("$object" in value) return objects[value.$object];
  return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, decode(one, objects)]));
};
const encode = (value) => {
  if (value === undefined) return undef;
  if (typeof value === "string" && value.length > 300) return { $text: [value.length, value.slice(0, 60)] };
  if (typeof value === "number" && !Number.isFinite(value)) return number(String(value));
  if (typeof value === "function") return func(value.toString());
  if (value === null || typeof value !== "object") return value;
  if (value instanceof Uint8Array) return { $bytes: [...value] };
  if (Array.isArray(value)) return value.map(encode);
  return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, encode(one)]));
};

// The classes, the derived before their base, each with the fields that a row shows.
const classes = [
  ["Browsers", facade.BrowsersFacade, () => ({})],
  ["Browser", facade.Browser, (one) => ({ browserId: one.browserId, type: one.type, generation: one.generation, id: one.id, backend: one.backend })],
  ["Tabs", facade.BrowserTabs, () => ({})],
  ["BrowserUser", facade.BrowserUser, () => ({})],
  ["Tab", facade.Tab, (one) => ({ id: one.id, viewport: one.viewportSize() })],
  ["RawTab", facade.RawTab, () => ({})],
  ["VisibilityBrowserCapability", facade.VisibilityBrowserCapability, (one) => ({ id: one.id, description: one.description })],
  ["BrowserCapability", facade.BrowserCapability, (one) => ({ id: one.id, description: one.description })],
  ["BrowserCapabilityCollection", facade.BrowserCapabilityCollection, () => ({})],
  ["BrowserRecordingAPI", facade.BrowserRecordingAPI, () => ({})],
  ["ConfirmDialog", facade.ConfirmDialog, (one) => ({ type: one.type })],
  ["PromptDialog", facade.PromptDialog, (one) => ({ type: one.type })],
  ["BeforeUnloadDialog", facade.BeforeUnloadDialog, (one) => ({ type: one.type })],
  ["AlertDialog", facade.AlertDialog, (one) => ({ type: one.type })],
  ["PlaywrightAPI", playwright.PlaywrightAPI, () => ({})],
  ["PlaywrightLocator", playwright.PlaywrightLocator, () => ({})],
];

const good = (more = {}) => ({ ok: true, elapsedMs: 0, ...more });
const bad = (code, message) => ({ ok: false, elapsedMs: 0, error: { code, message } });
const throws = (message) => ({ $throws: message });

function client(name, infos, answers) {
  const log = [];
  const counts = new Map();
  let closed = false;
  const next = (key, list) => {
    const count = counts.get(key) ?? 0;
    counts.set(key, count + 1);
    const answer = list[Math.min(count, list.length - 1)];
    if (answer?.$throws) throw new Error(answer.$throws);
    return structuredClone(answer);
  };
  const transport = {
    list: async () => {
      log.push(["list"]);
      // A count of its own: `list` is a command as well.
      return next("the transport's list", infos);
    },
    execute: async (id, generation, command) => {
      log.push(["execute", id, generation, encode(command)]);
      const key = [`${id} ${command.method}`, command.method].find((one) => one in answers);
      if (key === undefined) {
        gaps.push(`${name}: ${command.method}`);
        return good();
      }
      return next(key, answers[key]);
    },
  };
  const assertAvailable = () => {
    if (closed) throw new Error("The browser client is closed");
  };
  const own = new facade.BrowsersFacade(transport, { assertAvailable });
  const bare = hidden || name.endsWith("of the client");
  return { log, browsers: bare ? own : own.asRuntimeObject(), close: () => (closed = true) };
}

async function calls(name, infos, answers, steps) {
  const { log, browsers, close } = client(name, infos, answers);
  const objects = [];
  const identities = new Map();
  const shown = (value, index) => {
    if (Array.isArray(value)) return value.map((one) => shown(one, index));
    if (value === null || typeof value !== "object" || value instanceof Uint8Array) return encode(value);
    const property = steps[index].get;
    const found = property === "cua" ? ["CUAAPI", 0, () => ({})] : property === "dom_cua" ? ["DomCUAAPI", 0, () => ({})] : classes.find(([, type]) => value instanceof type);
    if (!found) return encode(value);
    if (identities.has(value)) return { $same: identities.get(value) };
    identities.set(value, index);
    return { $class: found[0], fields: encode(found[2](value)) };
  };
  const done = [];
  for (const [index, one] of steps.entries()) {
    log.length = 0;
    let outcome;
    try {
      const on = one.on === "api" ? browsers : objects[one.on];
      let given;
      if (one.on === "guard") given = void close();
      else if ("get" in one) given = on[one.get];
      else if ("item" in one) given = on[one.item];
      else if ("shows" in one) given = one.shows in on;
      else given = await on[one.method](...one.args.map((arg) => decode(arg, objects)));
      objects.push(given);
      outcome = { value: shown(given, index) };
    } catch (error) {
      objects.push(undefined);
      outcome = { error: { name: error.name, message: error.message, ...(error.cause ? { cause: error.cause.name } : {}) } };
    }
    // What a step has begun goes out before the next one.
    await new Promise((settled) => setImmediate(settled));
    done.push({ ...one, log: [...log], outcome });
  }
  lines.push(asLine({ kind: "calls", name, infos, answers, steps: done }));
}

const iab = {
  id: "iab-1", generation: 1, type: "iab", name: "In-app",
  capabilities: { browser: [{ id: "visibility", description: "Shows the browser" }, { id: "other", description: "Another" }], tab: [{ id: "visibility", description: "Of a tab" }, { id: "notes", description: "Notes" }] },
};
const cdp = { id: "cdp-1", generation: 7, type: "cdp", name: "Headless", capabilities: {}, metadata: { kind: "test" } };
const extension = { id: "ext-1", generation: 3, type: "extension", name: "Extension", capabilities: { browser: [], tab: [] } };
const size = (width, height) => ({ width, height });
const one = { tabId: "t1", url: "http://127.0.0.1/a", title: "A", viewport: size(800, 600) };
const two = { tabId: "t2", url: "", title: "", viewport: size(1024, 768), active: true };
const three = { tabId: "t3", url: "http://127.0.0.1/c", title: "C", viewport: size(640, 480), active: false, lifecycle: "handoff" };
const fresh = { tabId: "n1", url: "about:blank", title: "", viewport: size(1280, 720), active: true };
const tab = (summary) => good({ tab: summary });
const url = "http://127.0.0.1/a";

const finish = () => {
  const text = `${lines.join("\n")}\n`;
  if ((hidden || inner) && text.includes("on[one.method]")) gaps.push("a hidden name");
  if (gaps.length > 0 || text.includes("/media/") || text.includes("/home/")) {
    console.error(`browser_facade_probe: NOT WRITTEN; ${gaps.length} gaps (${[...new Set(gaps)].slice(0, 8).join("; ")}), a path: ${/\/(media|home)\//.test(text)}`);
    process.exit(1);
  }
  writeFileSync(out, text);
  const rows = lines.map((line) => JSON.parse(line));
  const chains = rows.filter((row) => row.kind === "calls");
  console.log(`browser_facade_probe: ${chains.length} chains with ${chains.reduce((sum, row) => sum + row.steps.length, 0)} steps, ${rows.length - chains.length} rows of names, ${text.length} bytes`);
};
const dialog = (type, more = {}) => good({ dialog: { type, message: "Say", ...more } });

if (hidden) {
  const names = ["Tabs.finalize", "BrowserUser.claimTab", "BrowserUser.history", "Tab.finalize", "Tab.markDeliverable", "Tab.markHandoff"];
  const allowed = { ...iab, apiSupportOverrides: Object.fromEntries(names.map((name) => [name, true])) };
  const done = [good()];
  await calls("no browser", [[]], {}, [api("current"), api("listTabs"), api("tab", "t9"), step(2, "getState"), step(2, "reload")]);
  await calls("a list that fails", [throws("no transport")], {}, [api("current"), api("tab", "t1"), step(1, "back"), step(1, "back")]);
  await calls("current", [[iab]], { list: [good({ tabs: [one, two, three] }), good({ tabs: [one, three] }), good({ tabs: [] }), good(), bad("execution_error", "no")], newTab: [tab(fresh)] }, [api("current"), api("current"), api("current"), api("current"), api("current")]);
  await calls("listTabs", [[iab]], { list: [good({ tabs: [one, two] }), good()], getState: done, handleDialog: done, getDialog: [dialog("confirm")], playwright: [good({ value: 3 })], recordingStart: done }, [
    api("listTabs"), item(0, 0), item(0, 1), step(1, "getState"), get(1, "cua"), shows(4, "drag"), shows(4, "unknown"), step(1, "getJsDialog"), shows(7, "respond"), step(7, "accept"), get(1, "playwright"), step(10, "locator", "a"), shows(11, "selector"), shows(10, "owner"), step(11, "count"), api("listTabs"), step(2, "viewportSize"), get(1, "recording"), shows(17, "run"),
  ]);
  await calls("tab", [[cdp, iab], [iab], [cdp]], { navigate: done, reload: done, snapshot: done }, [
    api("tab", "t5"), step(0, "goto", url), step(0, "reload"), get(0, "capabilities"), step(3, "list"), api("tab", ""), step(5, "reload"), api("tab"), step(7, "reload"), api("tab", 5), step(9, "reload"), step(0, "viewportSize"), shows(0, "execute"),
  ]);
  await calls("documentation", [[iab]], {}, [api("documentation"), api("documentation", "visibility"), api("documentation", "no-such-name"), api("documentation", ""), step("guard", "close"), api("documentation"), api("tab", "t1"), step(6, "reload")]);
  await calls("tabs", [[allowed]], { list: [good({ tabs: [one] })], activateTab: [tab(one)], finalizeTabs: [good(), good(), good(), good(), good(), good(), good(), good(), bad("execution_error", "no")] }, [
    api("getDefault"), get(0, "tabs"), step(1, "get", "t1"), step(1, "finalize"), step(1, "finalize", { keep: ["x"] }), step(1, "finalize", { keep: [{ tab: "t1", status: "handoff" }, { tab: made(2), status: "deliverable" }, { tab: { id: "t3", more: 1 }, extra: 1 }, { tab: { id: 5 }, status: 7 }, { tab: 5 }] }),
    step(1, "finalize", null), step(1, "finalize", { keep: null }), step(1, "finalize", { keep: 5 }), step(1, "finalize", { keep: "ab" }), step(1, "finalize", { keep: [null] }), step(1, "finalize", { keep: [undef] }), step(1, "finalize", { keep: [{ tab: null }] }), step(1, "finalize", { keep: [{}] }), step(1, "finalize", { keep: [] }), step(1, "finalize", 5),
    step(1, "finalize", { keep: [] }), step(1, "finalize", { keep: [] }), step(1, "finalize", { keep: [] }),
  ]);
  await calls("the user", [[allowed]], { claimTab: [tab(three), tab(one), tab(one), good()] }, [
    api("getDefault"), get(0, "user"), step(1, "claimTab", "u1"), step(1, "claimTab", { id: "u2", title: "x" }), step(1, "claimTab", 5), step(1, "claimTab", {}), step(1, "claimTab"), step(1, "claimTab", null), step(1, "history"), step(1, "history", { limit: 1 }), step(1, "history", null),
  ]);
  const acts = { newTab: [tab(fresh)], click: done, finalize: done, markDeliverable: done, markHandoff: [good(), bad("execution_error", "no")] };
  await calls("a tab", [[allowed]], acts, [api("open"), step(0, "finalize"), step(0, "finalize", { deliverable: true, more: 1 }), step(0, "finalize", null), step(0, "markDeliverable"), step(0, "markHandoff"), step(0, "markHandoff"), api("getDefault"), get(7, "default"), step(8, "markDeliverable"), step(7, "createTab"), step(10, "markHandoff")]);
  await calls("the downloads", [[iab]], acts, [
    api("getDefault"), step(0, "createTab", "t1"), get(1, "cua"), step(2, "downloadMedia", { x: 1, y: 2, timeoutMs: 5 }), step(2, "downloadMedia", {}), step(2, "downloadMedia"), get(1, "dom_cua"), step(6, "downloadMedia", { node_id: "e1", timeoutMs: 1 }), step(6, "downloadMedia", {}), step(6, "downloadMedia"), get(1, "cua"),
  ]);
  await calls("dialogs", [[iab]], { getDialog: [dialog("prompt"), dialog("alert"), dialog("confirm"), dialog("beforeunload")], handleDialog: [good(), good(), good(), good(), good(), good(), good(), bad("timeout", "late")] }, [
    api("getDefault"), step(0, "createTab", "t1"), step(1, "getJsDialog"), step(1, "getJsDialog"), step(1, "getJsDialog"), step(1, "getJsDialog"), step(2, "accept", "text"), step(2, "accept"), step(2, "accept", 5), step(2, "dismiss"), step(3, "dismiss"), step(4, "accept", "x"), step(4, "dismiss"), step(5, "dismiss"), get(5, "type"),
  ]);
  finish();
  process.exit(0);
}

if (inner) {
  const without = (info, names, more = {}) => ({ ...info, apiSupportOverrides: { ...Object.fromEntries(names.map((name) => [name, false])), ...more } });
  const done = [good()];
  const acts = { newTab: [tab(fresh)], getState: done, navigate: done, snapshot: done, getDialog: [dialog("confirm")], handleDialog: done, markDeliverable: done, markHandoff: done, list: [good({ tabs: [one, two] })], activateTab: [tab(one)] };
  await calls("a tab without its helpers", [[without(iab, ["Tab.getState", "Tab.goto", "Tab.getDialog", "Tab.snapshot"])]], acts, [
    api("getDefault"), step(0, "createTab", "t1"), step(1, "url"), step(1, "title"), step(1, "navigate", url), step(1, "getJsDialog"), get(1, "dom_cua"), step(6, "get_visible_dom"), shows(1, "goto"),
  ]);
  if (process.argv.at(-1) === "try") {
    console.log(lines[0].slice(0, 2400));
    process.exit(0);
  }
  await calls("a tab without its answer to a dialog", [[without(iab, ["Tab.handleDialog"])]], acts, [api("getDefault"), step(0, "createTab", "t1"), step(1, "getJsDialog"), step(2, "accept"), step(2, "dismiss")]);
  await calls("a tab without its id", [[without(iab, ["Tab.id"], { "Tab.markDeliverable": true, "Tab.markHandoff": true })]], acts, [api("getDefault"), step(0, "createTab", "t1"), shows(1, "id"), step(1, "markDeliverable"), step(1, "markHandoff")]);
  await calls("a browser without its names", [[without(iab, ["Browser.browserId", "Browser.type"])]], acts, [api("getDefault"), shows(0, "browserId"), shows(0, "type"), get(0, "id"), get(0, "backend")]);
  await calls("open without goto", [[without(iab, ["Tab.goto"])]], acts, [api("open"), api("open", url), api("open", url, { reuseTab: false })]);
  await calls("open without new", [[without(iab, ["Tabs.new"])]], acts, [api("open"), api("open", url), api("open", "http://127.0.0.1/none")]);
  await calls("open without tabs", [[without(iab, ["Browser.tabs"])]], acts, [api("open"), api("open", url), api("open", url, { reuseTab: false })]);
  await calls("getForUrl without tabs", [[without(iab, ["Browser.tabs"]), without(cdp, ["Tabs.list"])]], acts, [api("getForUrl", url), api("getForUrl", "https://example.com/")]);
  await calls("without tabs, of the client", [[without(iab, ["Browser.tabs"])]], acts, [api("current"), api("listTabs")]);
  await calls("without list and selected, of the client", [[without(iab, ["Tabs.list", "Tabs.selected"])]], acts, [api("current"), api("listTabs")]);
  await calls("without new, of the client", [[without(iab, ["Tabs.new"])]], { ...acts, list: done }, [api("current"), api("listTabs")]);
  finish();
  process.exit(0);
}

// The browsers.
await calls("the browsers",[[iab, cdp]], {}, [
  api("list"), api("get", "iab-1"), api("get", "cdp"), api("get", "extension"), api("get"), api("get", { a: 1 }), api("getDefault"), api("get", "iab"), get(1, "default"), get(1, "tabs"), get(1, "tabs"), get(1, "user"), get(1, "capabilities"), step(1, "asRuntimeObject"),
]);
await calls("no browser", [[]], {}, [
  api("list"), api("getDefault"), api("getForUrl", url), api("get", "x"), api("open", url), api("current"), api("listTabs"), api("tab", "t9"), step(7, "getState"), step(7, "reload"),
]);
await calls("a list that fails", [throws("no transport")], {}, [api("list"), api("getDefault"), api("getForUrl", url), api("open"), api("tab", "t1"), step(4, "back")]);
await calls("a new generation", [[iab], [{ ...iab, generation: 2 }], [{ ...iab, generation: 2, name: "Renamed", capabilities: { tab: [] }, apiSupportOverrides: { "Tab.screenshot": false, "Tab.cua": false, "CUAAPI.drag": false, "Tabs.new": false, "Browser.user": false } }], [iab]], { newTab: [tab(fresh)], getState: [good()], nameSession: [good()] }, [
  api("getDefault"), step(0, "nameSession", "one"), api("getDefault"), step(0, "nameSession", "two"), get(2, "default"), get(2, "tabs"), step(5, "new"), get(6, "cua"), get(6, "capabilities"), shows(6, "screenshot"), shows(7, "drag"),
  api("getDefault"), shows(6, "screenshot"), shows(6, "cua"), shows(7, "drag"), shows(7, "click"), shows(5, "new"), shows(5, "list"), shows(2, "user"), step(8, "list"), get(2, "capabilities"), step(20, "list"), step(2, "createTab", "t5"), get(22, "capabilities"), step(23, "list"),
  api("getDefault"), shows(6, "screenshot"),
]);

// The choice by an address.
const many = [iab, cdp, extension];
await calls("getForUrl", [many], { "iab-1 list": [good({ tabs: [two] })], "cdp-1 list": [good({ tabs: [one, three] })], "ext-1 list": [bad("execution_error", "no list")] }, [
  api("getForUrl", url), api("getForUrl", "http://127.0.0.1/zzz"), api("getForUrl", "http://localhost/x"), api("getForUrl", "https://example.com/"), api("getForUrl", "no address"), api("getForUrl", ""),
]);
await calls("getForUrl with one browser", [[cdp]], {}, [api("getForUrl", url), api("getForUrl")]);
await calls("getForUrl without a tab", [many], { list: [good()] }, [api("getForUrl", url), api("getForUrl", "https://example.com/")]);

// Opening.
const opening = { newTab: [tab(fresh)], navigate: [good()], list: [good({ tabs: [one, two, three] })], activateTab: [tab({ ...one, active: true })] };
await calls("open", [[iab]], opening, [
  api("open"), api("open", ""), api("open", url), api("open", url, { reuseTab: false }), api("open", url, { reuseTab: 0 }), api("open", "http://127.0.0.1/none"), api("open", url, null), api("open", undef, null), api("open", null), api("open", url, {}), api("open", "no address"),
]);
await calls("open, no tab to reuse", [[iab]], { ...opening, list: [good()] }, [api("open", url)]);
await calls("open, the list fails", [[iab]], { ...opening, list: [bad("execution_error", "no list")] }, [api("open", url)]);
await calls("open, the list is lost", [[iab]], { ...opening, list: [throws("gone")] }, [api("open", url)]);
await calls("open, the tab does not come up", [[iab]], { ...opening, activateTab: [good()] }, [api("open", url)]);
await calls("open, the address fails", [[iab]], { ...opening, navigate: [bad("timeout", "late")] }, [api("open", url), api("open", "http://127.0.0.1/none")]);
await calls("open, no new tab", [[iab]], { ...opening, newTab: [bad("cancelled", "stopped"), good()] }, [api("open"), api("open")]);
await calls("current", [[iab]], { list: [good({ tabs: [one, two, three] }), good({ tabs: [one, three] }), good({ tabs: [] }), good(), bad("execution_error", "no")], newTab: [tab(fresh)] }, [api("current"), api("current"), api("current"), api("current"), api("current")]);
await calls("listTabs", [[iab]], { list: [good({ tabs: [one, two] }), good()], getState: [good()], getDialog: [good({ dialog: { type: "confirm", message: "Sure?" } })] }, [
  api("listTabs"), item(0, 0), item(0, 1), step(1, "getState"), get(1, "cua"), shows(4, "drag"), shows(4, "unknown"), step(1, "getJsDialog"), shows(7, "respond"), get(1, "playwright"), step(9, "locator", "a"), shows(10, "selector"), api("listTabs"),
]);
await calls("tab", [[cdp, iab], [iab], [cdp]], { navigate: [good()], reload: [good()], snapshot: [good()] }, [
  api("tab", "t5"), step(0, "goto", url), step(0, "reload"), get(0, "capabilities"), step(3, "list"), api("tab", ""), step(5, "reload"), api("tab"), step(7, "reload"), api("tab", 5), step(9, "reload"), step(0, "viewportSize"),
]);

// The tabs of a browser.
await calls("tabs", [[iab]], { list: [good({ tabs: [one, two, three] })], activateTab: [tab(one), good(), bad("backend_unavailable", "gone")], newTab: [tab(fresh), good()], finalizeTabs: [good(), good(), good(), good(), bad("execution_error", "no")] }, [
  api("getDefault"), get(0, "tabs"), step(1, "list"), step(1, "selected"), step(1, "get", "t1"), step(1, "get", "t1"), step(1, "get", "t3"), step(1, "get", "t4"), step(1, "get"), step(1, "get", 5), step(1, "new"), step(1, "new"),
  step(1, "finalize"), step(1, "finalize", { keep: ["x"] }), step(1, "finalize", { keep: [{ tab: "t1", status: "handoff" }, { tab: made(4), status: "deliverable" }, { tab: { id: "t3", more: 1 }, extra: 1 }, { tab: { id: 5 }, status: 7 }, { tab: 5 }] }),
  step(1, "finalize", null), step(1, "finalize", { keep: null }), step(1, "finalize", { keep: 5 }), step(1, "finalize", { keep: [null] }), step(1, "finalize", { keep: [undef] }), step(1, "finalize", { keep: [{ tab: null }] }), step(1, "finalize", { keep: [{}] }), step(1, "finalize", { keep: [] }),
  step(1, "reuse", url), step(1, "reuse", "http://127.0.0.1/none"),
]);
await calls("no tabs", [[cdp]], { list: [good(), good({ tabs: [] }), bad("execution_error", "no list")] }, [api("getDefault"), get(0, "tabs"), step(1, "list"), step(1, "selected"), step(1, "list"), step(1, "get", "t1")]);
await calls("the user", [[iab]], { listUserTabs: [good({ userTabs: [{ id: "u1", lastOpened: "now", tabGroup: "g", title: "U", url }, { id: "u2" }] }), good(), bad("execution_error", "no")], claimTab: [tab(three), tab(one), tab(one), good()] }, [
  api("getDefault"), get(0, "user"), step(1, "openTabs"), step(1, "openTabs"), step(1, "openTabs"), step(1, "claimTab", "u1"), step(1, "claimTab", { id: "u2", title: "x" }), step(1, "claimTab", 5), step(1, "claimTab", {}), step(1, "claimTab"), step(1, "claimTab", null), step(1, "history"), step(1, "history", { limit: 1 }), step(1, "history", null),
]);
await calls("the browser", [[iab]], { nameSession: [good(), good(), bad("execution_error", "no name")], recordingStart: [good()] }, [
  api("getDefault"), step(0, "documentation"), step(0, "nameSession", "a name"), step(0, "nameSession", "  \t"), step(0, "nameSession", ""), step(0, "nameSession"), step(0, "nameSession", null), step(0, "nameSession", 5), step(0, "nameSession", {}), step(0, "nameSession", " x "), step(0, "nameSession", "y"),
  step(0, "executeCommand", { method: "recordingStart", more: undef }), step(0, "createTab", "t7"), step(0, "createTab"),
]);
await calls("documentation", [[iab]], {}, [api("documentation"), api("documentation", "visibility"), api("documentation", "no-such-name"), api("documentation", ""), api("documentation", null)]);
await calls("capabilities", [[iab]], { browserVisibilityGet: [good({ value: true }), good({ value: "yes" }), good(), bad("execution_error", "no")], browserVisibilitySet: [good(), good(), bad("execution_error", "no")] }, [
  api("getDefault"), get(0, "capabilities"), step(1, "list"), step(1, "get", "visibility"), step(3, "get"), step(3, "get"), step(3, "get"), step(3, "get"), step(3, "set", true), step(3, "set", false), step(3, "set", true), step(3, "set", 1), step(3, "set"),
  step(3, "documentation"), step(1, "get", "other"), step(14, "documentation"), step(1, "get", "none"), step(1, "get"), get(0, "default"), get(18, "capabilities"), step(19, "list"), step(19, "get", "visibility"), step(19, "get", "none"),
]);
await calls("the guard", [[iab]], { newTab: [tab(fresh)], getState: [good()] }, [
  api("open"), api("getDefault"), get(1, "capabilities"), step(2, "get", "visibility"), get(0, "capabilities"), step("guard", "close"),
  api("list"), api("getDefault"), api("documentation"), step(0, "getState"), step(2, "list"), step(2, "get", "visibility"), step(3, "get"), step(3, "documentation"), step(4, "list"), step(1, "documentation"), step(1, "nameSession", "n"), step(0, "viewportSize"), api("tab", "t1"), step(18, "reload"),
]);

// One tab.
const everything = {
  newTab: [tab(fresh)], navigate: [good()], back: [good()], forward: [good()], reload: [good()], click: [good()], type: [good()], press: [good()], scroll: [good()], hover: [good()], select: [good()], check: [good()], drag: [good()], close: [good()], finalize: [good()],
  markDeliverable: [good()], markHandoff: [good()], cuaDrag: [good()], cuaKeypress: [good()], cuaScroll: [good()], domCuaScroll: [good()], browserViewportSet: [good()], handleDialog: [good()], playwright: [good({ value: 3 })],
};
const state = { url, title: "A", canGoBack: true, canGoForward: false, scrollX: 1, scrollY: 2.5 };
const element = { ref: "e1", tag: "a", text: "Go", selector: "#a", xpath: "/a", rect: { x: 1, y: 2, width: 3, height: 4 }, inViewport: true };
const snapshot = { url, title: "A", elements: [element], truncated: false };
const image = { base64: "AAEC/w==", mimeType: "image/png" };
const o = (method, ...args) => step(0, method, ...args);
await calls("a tab asks", [[iab]], { ...everything, getState: [good({ state }), good({ state }), good({ state }), good({ state: { ...state, url: "", title: "" } }), good({ state: { ...state, url: "", title: "" } }), good(), bad("timeout", "late")], screenshot: [good({ image }), good({ image }), good({ image }), good(), bad("timeout", "late")], snapshot: [good({ snapshot }), good({ snapshot }), good()], elementInfo: [good({ element }), good(), good(), bad("timeout", "late")], evaluate: [good({ value: { a: [1, null] } }), good({ value: null }), good()], getDialog: [good({ dialog: null })] }, [
  api("open"), o("getState"), o("url"), o("title"), o("url"), o("title"), o("getState"), o("getState"), o("screenshot"), o("screenshot", { fullPage: true, clip: { x: 0, y: 0, width: 1, height: 1 }, more: 1 }), o("screenshot", { method: "back", tabId: "other" }), o("screenshot", null), o("screenshot"),
  o("snapshot"), o("snapshot", { maxElements: 5, includeHidden: true }), o("snapshot", "ab"), o("elementInfo", 1, 2), o("elementInfo", "1"), o("elementInfo"), o("elementInfo", 1, 2),
  o("evaluate", "1 + 1"), o("evaluate", func("() => document.title")), o("evaluate", ""), o("evaluate"), o("evaluate", 5), o("getDialog"), o("getJsDialog"),
]);
const at = { x: 1, y: 2, button: "right", doubleClick: true, modifiers: ["Alt"], more: 1 };
await calls("a tab acts", [[iab]], everything, [
  api("open"), o("goto", url), o("navigate", url), o("goto"), o("goto", 5), o("back"), o("forward"), o("reload"), o("click", "e1"), o("click", "e1", { button: "right", modifiers: ["Alt"] }), o("click", "e1", { ref: "e2" }), o("click", at), o("click", at, { button: "left", y: 9 }), o("click", {}), o("click", 5), o("click", null), o("click"), o("click", ""),
  o("type", "text"), o("type", "text", { ref: "e1", more: 1 }), o("type"), o("type", "text", null), o("press", "Enter"), o("press", "a", { ref: "e1", modifiers: ["Shift"], more: 1 }), o("scroll", { y: 5 }), o("scroll", { ref: "e1", x: 1, y: number("NaN") }), o("scroll"), o("hover", "e1"), o("hover", { x: 1, y: 2, more: 1 }), o("hover", null), o("hover"), o("hover", 5),
  o("select", "e1", ["a"]), o("select", "e1", "a"), o("select"), o("check", "e1"), o("check", "e1", false), o("check", "e1", undef), o("check", "e1", null), o("drag", "e1", "e2"), o("drag", { x: 1, y: 2 }, { x: 3, y: 4 }, { modifiers: ["Alt"], more: 1 }), o("drag", "e1", { x: 3, y: 4 }), o("drag"), o("drag", { x: 1, y: 2 }, "e2", { from: "other" }),
  o("close"), o("finalize"), o("finalize", { deliverable: true, more: 1 }), o("finalize", null), o("markDeliverable"), o("markHandoff"), o("handleDialog", true, "text"), o("handleDialog", false), o("handleDialog"),
]);
await calls("a tab fails", [[iab]], { newTab: [tab(fresh)], navigate: [bad("execution_error", "no way"), { ok: false, elapsedMs: 0 }, throws("gone")] }, [api("open"), o("goto", url), o("goto", url), o("goto", url)]);
await calls("the size", [[iab]], { newTab: [tab(fresh)], back: [good()], browserViewportSet: [good(), good(), bad("execution_error", "no"), good()] }, [
  api("open"), o("viewportSize"), o("setViewportSize", size(1000, 700)), o("viewportSize"), o("setViewportSize", { width: 900, height: 701, more: { a: 1 } }), o("viewportSize"), o("setViewportSize", size(1001, 700)), o("viewportSize"),
  ...[size(1, 700), size(100000, 700), size(1000, 1), size(1000, 100000), size(1000.5, 700), size("1000", 700), size(1000), {}, null, undef, "x", 5].map((value) => o("setViewportSize", value)), o("viewportSize"), get(0, "id"), o("setViewportSize", { height: 700, width: 1000, method: "back" }),
]);
const c = (method, ...args) => step(1, method, ...args);
const keys = ["Alt", "a", "Shift", "ControlOrMeta", "alt", 5];
await calls("cua", [[iab]], everything, [
  api("open"), get(0, "cua"), c("click", { x: 1, y: 2 }), c("click", { x: 1, y: 2, button: 1, keypress: keys }), c("click", { x: 1, y: 2, button: 2, keypress: [] }), c("click", { x: 1, y: 2, button: 3, keypress: ["b"] }), c("click", { x: 1, y: 2, button: 4 }), c("click", { button: null }), c("click", { button: "1" }), c("click", {}), c("click"), c("click", null), c("click", { keypress: null }), c("click", { keypress: "Alt" }), c("click", { keypress: 5 }), c("click", { keypress: {} }),
  c("double_click", { x: 1, y: 2, keypress: ["Meta"], button: 3 }), c("double_click", { x: 1 }), c("double_click"), c("downloadMedia", { x: 1, y: 2, timeoutMs: 5 }), c("downloadMedia"), c("drag", { path: [{ x: 1, y: 2 }, { x: 3, y: 4, more: 1 }], keys: ["Control"] }), c("drag", { path: [] }), c("drag", {}), c("drag", { path: null }), c("drag", { path: 5 }), c("drag", { path: "" }), c("drag", { path: "ab" }), c("drag"),
  c("keypress", { keys: ["a", "b"] }), c("keypress", {}), c("keypress"), c("move", { x: 1, y: 2 }), c("move", { x: 1, y: 2, keys: ["Alt"] }), c("move"), c("scroll", { x: 1, y: 2, scrollX: 3, scrollY: 4, keypress: ["Alt"] }), c("scroll", { scrollY: 4 }), c("scroll"), c("type", { text: "t", more: 1 }), c("type", {}), c("type"), c("type", "x"),
]);
await calls("dom_cua", [[iab]], { ...everything, snapshot: [good({ snapshot }), good()] }, [
  api("open"), get(0, "dom_cua"), c("get_visible_dom"), c("get_visible_dom"), c("click", { node_id: "e1", more: 1 }), c("click", {}), c("click"), c("double_click", { node_id: "e1" }), c("double_click"), c("downloadMedia", { node_id: "e1", timeoutMs: 1 }), c("downloadMedia"), c("type", { text: "t" }), c("type"), c("scroll", { node_id: "e1", x: 1, y: 2 }), c("scroll", { y: 2 }), c("scroll"), c("keypress", { keys: ["Enter"] }), c("keypress"),
]);
await calls("dialogs",[[iab]], { newTab: [tab(fresh)], getDialog: [dialog("prompt", { defaultPrompt: "d" }), dialog("alert"), dialog("confirm"), dialog("prompt"), dialog("beforeunload"), good(), bad("timeout", "late")], handleDialog: [good(), good(), good(), good(), good(), good(), bad("timeout", "late")] }, [
  api("open"), o("getDialog"), o("getJsDialog"), o("getJsDialog"), o("getJsDialog"), o("getJsDialog"), o("getJsDialog"), o("getJsDialog"), step(2, "dismiss"), step(3, "dismiss"), step(3, "accept"), step(4, "accept", "text"), step(4, "accept"), step(4, "dismiss"), step(5, "dismiss"), get(4, "type"), shows(3, "respond"), shows(3, "accept"), shows(2, "accept"),
]);
const job = { id: "r1", status: "running", phase: "capturing", progress: 0.5, startedAt: 1, updatedAt: 2 };
await calls("recording", [[iab]], { newTab: [tab(fresh)], recordingStart: [good({ recording: job }), good({ recording: job }), good({ recording: job }), good(), bad("execution_error", "no")], recordingStatus: [good({ recording: job })], recordingCancel: [good({ recording: { ...job, status: "failed", phase: "failed", error: "e" } }), good()] }, [
  api("open"), get(0, "recording"), c("start"), c("start", { fps: 5, more: 1 }), c("start", null), c("start"), c("start"), c("status", "r1"), c("status", "r1", { outputPath: "out.webm", more: 1 }), c("status", "r1", { recordingId: "r2" }), c("status", "r1", null), c("status", ""), c("status"), c("status", 5), c("cancel", "r1"), c("cancel", "r1"), c("cancel", ""), c("cancel"),
]);
await calls("raw", [[iab]], { ...everything, getState: [good({ state }), bad("timeout", "late")], screenshot: [good({ image })], snapshot: [good({ snapshot })], elementInfo: [good({ element })], evaluate: [good({ value: 1 })], getDialog: [good({ dialog: null })] }, [
  api("open"), get(0, "raw"), c("getState"), c("getState"), c("navigate", url), c("screenshot"), c("screenshot", { ref: "e1", more: 1 }), c("back"), c("forward"), c("reload"), c("snapshot"), c("snapshot", { maxElements: 1 }), c("click", "e1"), c("click", "e1", { button: "left" }), c("click", at, { button: "left" }), c("click"), c("type", "t"), c("type", "t", { ref: "e1" }), c("press", "k", { ref: "e1", modifiers: ["Alt"] }), c("press", "k"),
  c("scroll", { x: 1 }), c("scroll"), c("hover", "e1"), c("hover", { x: 1, y: 2 }), c("hover"), c("select", "e1", ["a"]), c("check", "e1"), c("check", "e1", false), c("drag", "e1", "e2"), c("drag", { x: 1, y: 1 }, { x: 2, y: 2 }, { modifiers: [] }), c("close"), c("elementInfo", 1, 2), c("evaluate", "1"), c("evaluate", func("(a) => a")), c("evaluate"), c("getDialog"), c("handleDialog", true, "p"), c("handleDialog", false),
]);
await calls("playwright of a tab", [[iab]], { newTab: [tab(fresh)], playwright: [good({ value: 3 }), bad("timeout", "late")] }, [api("open"), get(0, "playwright"), c("locator", "a"), step(2, "count"), step(2, "click", { tabId: "x" }), shows(2, "selector"), shows(2, "click"), shows(1, "owner")]);

// The visible names.
const all = (object, type) => {
  const names = new Set(Object.keys(object));
  for (let proto = type?.prototype; proto && proto !== Object.prototype; proto = Object.getPrototypeOf(proto)) for (const name of Object.getOwnPropertyNames(proto)) names.add(name);
  names.delete("constructor");
  return [...names].sort();
};
const override = { ...iab, apiSupportOverrides: { "Tab.screenshot": false, "Tab.cua": false, "CUAAPI.drag": false, "Tabs.new": false, "Browser.user": false, "PlaywrightAPI.evaluate": false, "ConfirmDialog.accept": false, "Browsers.list": false } };
for (const [name, info] of [["iab", iab], ["cdp", cdp], ["override", override]]) {
  const answers = { newTab: [tab(fresh)], getDialog: ["alert", "confirm", "prompt", "beforeunload"].map((type) => dialog(type)), browserVisibilityGet: [good()] };
  const { browsers } = client(name, [[info]], answers);
  const browser = await browsers.getDefault();
  const user = Reflect.get(browser, "user") ?? null;
  // `open` works on hidden members only through the client itself.
  const page = info === override ? await browser.createTab("t1") : await browsers.open();
  const dialogs = [];
  for (let index = 0; index < 4; index += 1) dialogs.push(await page.getJsDialog());
  const objects = [
    ["Browsers", browsers, facade.BrowsersFacade], ["Browser", browser, facade.Browser], ["Tabs", browser.tabs, facade.BrowserTabs], ["BrowserUser", user, facade.BrowserUser], ["Tab", page, facade.Tab], ["CUAAPI", page.cua ?? null], ["DomCUAAPI", page.dom_cua ?? null],
    ["BrowserRecordingAPI", page.recording, facade.BrowserRecordingAPI], ["PlaywrightAPI", page.playwright, playwright.PlaywrightAPI], ["PlaywrightLocator", page.playwright.locator("a"), playwright.PlaywrightLocator],
    ["AlertDialog", dialogs[0], facade.AlertDialog], ["ConfirmDialog", dialogs[1], facade.ConfirmDialog], ["PromptDialog", dialogs[2], facade.PromptDialog], ["BeforeUnloadDialog", dialogs[3], facade.BeforeUnloadDialog],
  ].filter(([, object]) => object !== null);
  for (const [className, object, type] of objects) {
    // The names of the class, and those that an own property of an instance would hide from `ownKeys`.
    const names = all(object, type);
    lines.push(asLine({ kind: "members", descriptor: name, info, class: className, shown: names.filter((one) => one in object), hidden: names.filter((one) => !(one in object)) }));
  }
}

finish();
