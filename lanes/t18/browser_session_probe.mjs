// Lane t18: rows of the original's adapters/src/browser/session.ts, from its compiled form (dist) under
// node with a scripted library (browser_script.mjs). No browser, no network. The random ids of the tabs
// are numbered in the order in which they are seen ("tab:1").
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/browser_session_probe.mjs
import { writeFileSync } from "node:fs";
import { asLine, guard, scriptedLibrary } from "./browser_script.mjs";

const { here, adapter } = guard("browser_session_probe");
const { ManagedCdpSession } = await import(`${adapter}/session.js`);
const lines = [];

const page = (name, event = "page") => ({ object: "context", event, argument: { object: name } });
const made = (name) => ({ emit: [page(name)], object: name });
const closed = (name) => ({ object: name, event: "close", argument: {} });
const throws = (message, name) => ({ throws: { message, ...(name ? { name } : {}) } });
/** The answers of one page that is open and well. */
const open = (name, more = {}) => ({
  [`${name}.isClosed`]: [{ value: false }],
  [`${name}.bringToFront`]: [{}],
  [`${name}.close`]: [{ emit: [closed(name)] }],
  [`${name}.url`]: [{ value: `http://127.0.0.1/${name}` }],
  [`${name}.title`]: [{ value: `The ${name}` }],
  [`${name}.viewportSize`]: [{ value: { width: 800, height: 600 } }],
  [`${name}.setViewportSize`]: [{}],
  ...more,
});
const context = (pages, more = {}) => ({
  "context.pages": [{ list: pages.map((name) => ({ object: name })) }],
  "context.browser": [{ object: "browser" }],
  "context.close": [{}],
  "browser.isConnected": [{ value: true }],
  ...more,
});
const isClosed = (...values) => values.map((value) => ({ value }));

const step = (what, more = {}) => ({ do: what, ...more });
const emits = (object, event, argument = {}) => step("emit", { object, event, argument });
const dialog = (name) => ({ object: name });

async function run(name, script, steps) {
  const library = scriptedLibrary(script);
  const session = new ManagedCdpSession(library.object("context"));
  const seen = [];
  const mask = (id) => {
    if (id === undefined) return null;
    if (!seen.includes(id)) seen.push(id);
    return `tab:${seen.indexOf(id) + 1}`;
  };
  const real = (id) => (id?.startsWith("tab:") ? (seen[Number(id.slice(4)) - 1] ?? id) : id);
  const maskText = (text) => seen.reduce((all, id, index) => all.replaceAll(id, `tab:${index + 1}`), text);
  const state = () => ({
    tabs: session.tabIds.map(mask),
    active: mask(session.activeTabId),
    dialogs: seen.map((id) => library.nameOf(session.dialogFor(id)) ?? null),
  });
  const tab = (value) => ({ id: mask(value.id), page: library.nameOf(value.page) });
  const work = {
    emit: async ({ object, event, argument }) => library.emit(object, event, argument),
    createTab: async () => tab(await session.createTab()),
    ensureTab: async (one) => tab(await session.ensureTab(real(one.tab))),
    activateTab: async (one) => tab(await session.activateTab(real(one.tab))),
    closeTab: async (one) => session.closeTab(real(one.tab)),
    listTabs: async () => (await session.listTabs()).map((one) => ({ ...one, tabId: mask(one.tabId) })),
    clearDialog: async (one) => session.clearDialog(real(one.tab)),
    setViewport: async (one) => session.setViewport(real(one.tab), one.viewport),
    close: async () => session.close(),
  };
  const start = state();
  const done = [];
  for (const one of steps) {
    let outcome;
    try {
      const value = await work[one.do](one);
      outcome = { value: value ?? null };
    } catch (error) {
      outcome = { error: { name: error.name, message: maskText(error.message) } };
    }
    done.push({ ...one, ...outcome, state: state() });
  }
  lines.push(asLine({ kind: "session", name, script, start, steps: done, log: library.log }));
}

const ensures = (...tabs) => tabs.map((tab) => step("ensureTab", tab === undefined ? {} : { tab }));

await run("an empty context makes its tabs", { ...context([]), "context.newPage": [made("p1"), made("p2")], ...open("p1"), ...open("p2") }, [
  step("listTabs"), step("createTab"), step("createTab"), step("listTabs"), ...ensures(undefined, "tab:1", "tab:2", ""),
  step("closeTab"), ...ensures(undefined), step("closeTab", { tab: "tab:1" }), step("listTabs"),
]);
await run("a page without its event", { ...context([]), "context.newPage": [{ object: "p1" }], ...open("p1") }, [
  ...ensures(undefined), emits("p1", "close"), step("listTabs"),
]);
await run("pages that are there", { ...context(["p1", "p2", "p3"]), ...open("p1"), ...open("p2"), ...open("p3") }, [
  step("listTabs"), ...ensures(undefined, "tab:3", "tab:9", "p1"), step("activateTab", { tab: "tab:2" }), step("listTabs"),
  step("closeTab", { tab: "tab:1" }), step("closeTab", { tab: "tab:1" }), step("activateTab", { tab: "tab:1" }), step("closeTab"), step("closeTab"),
]);
await run("tabs that are closed", {
  ...context(["p1", "p2"]), "context.newPage": [made("p3")], ...open("p3"),
  ...open("p1", { "p1.isClosed": isClosed(true) }), ...open("p2", { "p2.isClosed": isClosed(false, false, true) }),
}, [...ensures("tab:1", undefined), step("listTabs"), ...ensures(undefined, undefined), step("closeTab", { tab: "tab:2" })]);
await run("a tab closed between two questions", { ...context(["p1", "p2"]), ...open("p1", { "p1.isClosed": isClosed(false, true) }), ...open("p2") }, [
  step("closeTab"), step("listTabs"),
]);
await run("a close without its event", { ...context(["p1", "p2"]), ...open("p1", { "p1.close": [{}] }), ...open("p2") }, [
  step("closeTab"), emits("p1", "close"), step("closeTab", { tab: "tab:2" }), ...ensures("tab:2"),
]);
await run("a title that fails and a page without a viewport", {
  ...context(["p1", "p2", "p3"]), ...open("p1", { "p1.title": [throws("Execution context was destroyed")] }),
  ...open("p2", { "p2.viewportSize": [{ value: null }], "p2.title": [{ value: "" }] }),
  ...open("p3", { "p3.isClosed": isClosed(true) }),
}, [step("listTabs")]);
await run("dialogs", { ...context(["p1", "p2"]), ...open("p1"), ...open("p2") }, [
  emits("p1", "dialog", dialog("d1")), emits("p2", "dialog", dialog("d2")), emits("p1", "dialog", dialog("d3")),
  step("clearDialog", { tab: "tab:1" }), step("clearDialog", { tab: "tab:9" }), emits("p1", "dialog", dialog("d4")),
  emits("p1", "close"), emits("p1", "dialog", dialog("d5")), emits("p1", "close"), step("closeTab", { tab: "tab:2" }), step("listTabs"),
]);
await run("a page that opens by itself", { ...context(["p1"]), ...open("p1"), ...open("p2") }, [
  emits("context", "page", { object: "p2" }), emits("p2", "dialog", dialog("d1")), step("listTabs"), emits("p1", "close"), emits("p2", "close"),
]);
await run("the last tab becomes the active one", { ...context(["p1", "p2", "p3"]), ...open("p1"), ...open("p2"), ...open("p3") }, [
  emits("p2", "close"), emits("p1", "close"), step("activateTab", { tab: "tab:3" }),
]);
await run("the viewport", { ...context(["p1", "p2"]), ...open("p1"), ...open("p2", { "p2.setViewportSize": [throws("Target closed")] }) }, [
  step("setViewport", { viewport: { width: 390, height: 844.5 } }), step("setViewport", { tab: "tab:1", viewport: null }),
  step("setViewport", { tab: "tab:2", viewport: null }), step("setViewport", { tab: "tab:7", viewport: null }),
]);
await run("a page that cannot be made", { ...context([]), "context.newPage": [throws("Target page, context or browser has been closed", "TargetClosedError")] }, [
  step("createTab"), ...ensures(undefined), step("closeTab"), step("setViewport", { viewport: null }),
]);
await run("a page that cannot come to the front", {
  ...context(["p1"]), ...open("p1", { "p1.bringToFront": [throws("no front")] }), "context.newPage": [made("p2")],
  ...open("p2", { "p2.bringToFront": [throws("no front either")] }),
}, [step("createTab"), step("activateTab", { tab: "tab:1" })]);
await run("a page that cannot be closed", { ...context(["p1", "p2"]), ...open("p1", { "p1.close": [throws("not closed")] }), ...open("p2") }, [
  step("closeTab"), ...ensures(undefined, "tab:1"), emits("p1", "close"),
]);
const withDialog = [emits("p1", "dialog", dialog("d1")), step("close"), step("listTabs"), step("close")];
await run("the end", { ...context(["p1"]), ...open("p1") }, withDialog);
await run("the end with a browser that is gone", { ...context(["p1"], { "context.browser": [{ value: null }] }), ...open("p1") }, withDialog);
await run("the end with a lost connection", { ...context(["p1"], { "browser.isConnected": [{ value: false }] }), ...open("p1") }, withDialog);
await run("the end that fails", { ...context(["p1"], { "context.close": [throws("too late")] }), ...open("p1") }, withDialog);
await run("the end with the events of its pages", {
  ...context(["p1", "p2"], { "context.close": [{ emit: [closed("p1"), closed("p2")] }] }), ...open("p1"), ...open("p2"),
}, withDialog);

writeFileSync(`${here}/browser_session_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_session_probe: ${lines.length} lines`);
