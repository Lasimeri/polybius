// Lane t18: rows of the original's adapters/src/browser/index.ts, from its compiled form (dist) under
// node with a scripted library (browser_script.mjs). No browser, no network. The cases of the
// original's tests/browser.test.ts are among the inputs.
//
// A case is a script and steps. An operation (`as`) that a step starts may settle in a later one: each
// step records what settled since the last one, in its order, how many calls the library had by then
// and how many timers run. Clock and timers stand still but for the step `tick`. The random id of the
// browser is BROWSER, the ids of the tabs are numbered in the order in which they are seen ("tab:1"),
// the browser's executable is EXECUTABLE.
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/browser_index_probe.mjs
import { writeFileSync } from "node:fs";
import { mock } from "node:test";
import { asLine, guard, scriptedLibrary } from "./browser_script.mjs";

const { here, adapter } = guard("browser_index_probe");
const { createManagedCdpBrowserRuntime } = await import(`${adapter}/index.js`);
const lines = [];

// The clock: node's own fake one, and a count of the timers that run.
mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_000_000 });
const running = new Set();
const { setTimeout: start, clearTimeout: stop } = globalThis;
globalThis.setTimeout = (work, after, ...rest) => {
  const timer = start(() => {
    running.delete(timer);
    work();
  }, after, ...rest);
  running.add(timer);
  return timer;
};
globalThis.clearTimeout = (timer) => {
  running.delete(timer);
  stop(timer);
};
const quiet = async () => {
  for (let round = 0; round < 25; round += 1) await new Promise((resolve) => setImmediate(resolve));
};

const value = (one) => ({ value: one });
const throws = (message, name) => ({ throws: { message, ...(name ? { name } : {}) } });
const lost = (b) => ({ sets: { [`${b}.isConnected`]: [value(false)] }, emit: [{ object: b, event: "disconnected", argument: {} }] });

/** Three browsers of two contexts each, every context with two pages. */
const page = (name, context) => ({
  [`${name}.isClosed`]: [value(false)],
  [`${name}.bringToFront`]: [{}],
  [`${name}.close`]: [{ emit: [{ object: name, event: "close", argument: {} }] }],
  [`${name}.url`]: [value(`http://127.0.0.1/${name}`)],
  [`${name}.title`]: [value(`The ${name}`)],
  [`${name}.viewportSize`]: [value({ width: 800, height: 600 })],
  [`${name}.setViewportSize`]: [{}],
  [`${name}.evaluate`]: [value({ scrollX: 0, scrollY: 0 })],
  [`${name}.goto`]: [value(null)],
  [`${name}.context`]: [{ object: context }],
});
const context = (name) => {
  const pages = [name.replace("c", "p"), name.replace("c", "q")];
  const made = (one) => ({ emit: [{ object: name, event: "page", argument: { object: one } }], object: one });
  return {
    [`${name}.pages`]: [{ list: [] }],
    [`${name}.newPage`]: pages.map(made),
    [`${name}.browser`]: [{ object: `b${Math.ceil(Number(name.slice(1)) / 2)}` }],
    [`${name}.close`]: [{}],
    [`${name}.newCDPSession`]: [{ object: "client" }],
    ...page(pages[0], name),
    ...page(pages[1], name),
  };
};
const browser = (index) => {
  const contexts = [`c${2 * index - 1}`, `c${2 * index}`];
  return {
    [`b${index}.isConnected`]: [value(true)],
    [`b${index}.close`]: [lost(`b${index}`)],
    [`b${index}.newContext`]: contexts.map((one) => ({ object: one })),
    ...context(contexts[0]),
    ...context(contexts[1]),
  };
};
const world = (more = {}) => ({
  "playwright.load": [{ object: "chromium" }],
  "chromium.executablePath": [value("EXECUTABLE")],
  "chromium.launch": [{ object: "b1" }, { object: "b2" }, { object: "b3" }],
  ...browser(1), ...browser(2), ...browser(3),
  "client.send": [value({ currentIndex: 0, entries: [{ id: 1, url: "about:blank" }] })],
  "client.detach": [{}],
  ...more,
});

const step = (what, more = {}) => ({ do: what, ...more });
const list = (as, more) => step("list", { as, session: "a", ...more });
const run = (as, command, more) => step("execute", { as, session: "a", generation: 1, command, ...more });
const tab = (as, more) => run(as, { method: "newTab" }, more);
const navigate = { method: "navigate", url: "http://127.0.0.1/x" };
const closeSession = (as, session = "a") => step("closeSession", { as, session });
const close = (as) => step("close", { as });
const letGo = (name) => step("letGo", { name });
const abort = (signal) => step("abort", { signal });
const turnEnded = (as, session, turn) => step("turnEnded", { as, session, ...(turn ? { turn } : {}) });
const tick = (ms) => step("tick", { ms });
const emit = (object, event, argument = {}) => step("emit", { object, event, argument });
const set = (answers) => step("set", { answers });

async function play(name, script, steps, options = {}) {
  const real = JSON.parse(JSON.stringify(script).replaceAll('"EXECUTABLE"', JSON.stringify(process.execPath)));
  const library = scriptedLibrary(real);
  const runtime = createManagedCdpBrowserRuntime({
    platform: "linux",
    env: {},
    ...options,
    loadPlaywright: async () => ({ chromium: await library.object("playwright").load() }),
  });
  const port = runtime.browserControlPort;
  const signals = new Map();
  const signalOf = ({ signal }) => {
    if (signal === undefined) return undefined;
    if (!signals.has(signal)) signals.set(signal, new AbortController());
    return signals.get(signal).signal;
  };
  let id = "cdp:none";
  const tabs = [];
  const masked = (one) =>
    JSON.parse(
      JSON.stringify(one)
        .replaceAll(id, "BROWSER")
        .replaceAll(JSON.stringify(process.execPath), '"EXECUTABLE"')
        .replace(/tab:[0-9a-f]{8}-[0-9a-f-]{27}/g, (one) => {
          if (!tabs.includes(one)) tabs.push(one);
          return `tab:${tabs.indexOf(one) + 1}`;
        }),
    );
  const known = (command) =>
    JSON.parse(JSON.stringify(command).replace(/tab:(\d+)/g, (text, index) => tabs[Number(index) - 1] ?? text));
  const of = (one) => ({ sessionId: one.session, ...(one.turn ? { turnId: one.turn } : {}), signal: signalOf(one) });
  let settled = [];
  const starts = {
    list: async (one) => {
      const found = await port.list(of(one));
      id = found[0].id;
      return found.map(({ id: own, generation, type, name: called }) => ({ id: own, generation, type, name: called }));
    },
    execute: (one) =>
      port.execute({ ...of(one), browserId: one.browser ?? id, browserGeneration: one.generation, command: known(one.command) }),
    turnEnded: (one) => port.turnEnded(of(one)),
    closeSession: (one) => port.closeSession(of(one)),
    close: () => runtime.close(),
  };
  const acts = {
    abort: (one) => {
      signalOf(one);
      signals.get(one.signal).abort();
    },
    letGo: (one) => library.letGo(one.name),
    tick: (one) => mock.timers.tick(one.ms),
    emit: (one) => library.emit(one.object, one.event, one.argument),
    set: (one) => library.set(one.answers),
  };
  const done = [];
  for (const one of steps) {
    settled = [];
    if (acts[one.do]) acts[one.do](one);
    else {
      const keep = (outcome) => settled.push([one.as, outcome]);
      starts[one.do](one).then(
        (outcome) => keep({ value: outcome ?? null }),
        (error) => keep({ error: { name: error.name, message: error.message } }),
      );
    }
    await quiet();
    done.push({ ...one, settled: masked(settled), calls: library.log.length, timers: running.size });
  }
  // The original swallows what a close throws, so a gap in the script would not show.
  const gap = library.log.find((one) => one.call && !(one.call in script));
  if (gap) throw new Error(`${name}: the script has no ${gap.call}`);
  lines.push(asLine({ kind: "case", name, ...(Object.keys(options).length ? { options } : {}), script, steps: done, log: masked(library.log) }));
  for (const timer of running) clearTimeout(timer);
}

// What makes a runtime at all.
for (const executablePath of ["relative/chromium", "/definitely/missing/chromium"]) {
  let outcome = "made";
  try {
    createManagedCdpBrowserRuntime({ platform: "linux", executablePath });
  } catch (error) {
    outcome = { name: error.name, message: error.message };
  }
  lines.push(asLine({ kind: "make", executablePath, outcome }));
}

const early = world({ "chromium.launch": [{ wait: "launch", object: "b1" }, { object: "b2" }] });
const slowContext = world({ "b1.newContext": [{ wait: "context", object: "c1" }, { object: "c2" }] });
const noContext = world({ "b1.newContext": [{ never: true }, { object: "c2" }] });
const slowGoto = world({ "p1.goto": [{ wait: "goto", value: null }, value(null)] });
const stuckContext = world({ "c1.close": [{ never: true }], "c2.close": [{ never: true }] });
const stuckBrowser = world({ "b1.close": [{ never: true }] });

// The launch.
await play("a descriptor only after the launch", world(), [list("l1"), list("l2"), close("x"), list("l3"), tab("n"), close("y")]);
await play("a launch that several wait for", early, [list("l1"), list("l2", { session: "b" }), letGo("launch"), list("l3")]);
await play("a waiter leaves the launch", early, [list("l1", { signal: "s" }), list("l2"), abort("s"), letGo("launch"), list("l3")]);
await play("the only waiter leaves the launch", early, [list("l1", { signal: "s" }), abort("s"), letGo("launch"), list("l2")]);
await play("a signal that has fired", world(), [abort("s"), list("l1", { signal: "s" }), list("l2"), tab("n", { signal: "s" }), list("l3", { signal: "s" })]);
await play("a launch that fails", world({ "chromium.launch": [throws("failed with ws://127.0.0.1:49152 at /x/profile-secret"), { object: "b1" }] }), [list("l1"), list("l2")]);
await play("a load that fails", world({ "playwright.load": [throws("Cannot find the package"), { object: "chromium" }] }), [list("l1"), list("l2")]);
await play("a load that comes later", world({ "playwright.load": [{ wait: "load", object: "chromium" }] }), [list("l1"), list("l2"), letGo("load")]);
await play("no executable", world({ "chromium.executablePath": [value("/definitely/missing/chromium")] }), [list("l1")], { platform: "win32" });
await play("a launch that ends during the shutdown", early, [list("l1"), close("x"), letGo("launch"), list("l2")]);
await play("a launch that never ends", world({ "chromium.launch": [{ never: true }] }), [list("l1"), close("x"), tick(1499), tick(1)]);
await play("a launch that ends after the shutdown", early, [list("l1"), close("x"), tick(1500), letGo("launch")]);
await play("a launch that fails during the shutdown", world({ "chromium.launch": [{ wait: "launch", ...throws("gone") }] }), [list("l1"), close("x"), letGo("launch")]);

// An abort that comes so many microtasks behind the answer of the launch: what the waiter gets, and
// whether the browser is closed. No test can replay these; they show how narrow the gap is.
for (let after = 0; after <= 12; after += 1) {
  const library = scriptedLibrary(JSON.parse(JSON.stringify(early).replace('"EXECUTABLE"', JSON.stringify(process.execPath))));
  const runtime = createManagedCdpBrowserRuntime({ platform: "linux", env: {}, loadPlaywright: async () => ({ chromium: library.object("chromium") }) });
  const controller = new AbortController();
  let outcome;
  runtime.browserControlPort.list({ sessionId: "a", signal: controller.signal }).then(() => (outcome = "descriptor"), (error) => (outcome = error.name));
  await quiet();
  library.letGo("launch");
  for (let round = 0; round < after; round += 1) await null;
  controller.abort();
  await quiet();
  lines.push(asLine({ kind: "gap", after, outcome, closed: library.log.some((one) => one.call === "b1.close") }));
}

// The sessions.
await play("a context for each session", world(), [
  list("l"), tab("n1"), tab("n2", { session: "b" }), tab("n3"), closeSession("ca"), closeSession("cb", "b"), tab("n4"), tab("n5", { session: "c" }),
]);
await play("two first commands of one session", slowContext, [list("l"), tab("n1"), tab("n2"), letGo("context"), run("t", { method: "list" })]);
await play("two sessions relaunch together", world({ "chromium.launch": [{ object: "b1" }, { wait: "again", object: "b2" }] }), [
  list("l"), closeSession("c", "z"), tab("n1"), tab("n2", { session: "b" }), letGo("again"),
]);
await play("a context that fails", world({ "b1.newContext": [throws("No context"), { object: "c1" }] }), [list("l"), tab("n1"), tab("n2")]);
await play("a session nobody knows closes the browser", world(), [list("l"), closeSession("c", "z"), list("l2"), tab("n")]);
await play("a session closed while its context is made", slowContext, [list("l"), tab("n"), closeSession("c"), letGo("context"), tab("m")]);
await play("a session closed, its context late", slowContext, [list("l"), tab("n"), closeSession("c"), tick(1499), tick(1), list("l2"), letGo("context")]);
await play("a session closed, its context never", noContext, [list("l"), tab("n"), closeSession("c"), tick(1500), list("l2")]);
await play("a late context beside another session", slowContext, [
  list("l"), tab("n"), tab("m", { session: "b" }), closeSession("c"), tick(1500), letGo("context"), run("t", { method: "list" }, { session: "b" }),
]);
await play("the shutdown while a context is made", slowContext, [list("l"), tab("n"), close("x"), letGo("context")]);
await play("the shutdown while a context never comes", noContext, [list("l"), tab("n"), close("x"), tick(1500)]);
await play("the shutdown and a context too late", slowContext, [list("l"), tab("n"), close("x"), tick(1500), letGo("context")]);
await play("a context that cannot close once it is refused", world({ "b1.newContext": [{ wait: "context", object: "c1" }], "c1.close": [{ never: true }] }), [
  list("l"), tab("n"), closeSession("c"), letGo("context"), tick(1500), tick(1500),
]);

// The browser that is lost.
await play("a lost browser raises the generation", world(), [
  list("l1"), tab("n1"), set({ "b1.isConnected": [value(false)] }), emit("b1", "disconnected"), run("s", { method: "getState" }), list("l2"),
  tab("n2", { generation: 2 }), emit("b1", "disconnected"), list("l3"),
]);
await play("a browser lost without its event", world(), [list("l1"), tab("n1"), set({ "b1.isConnected": [value(false)] }), run("t", { method: "list" }), list("l2")]);
await play("a browser lost while a command runs", world({ "p1.goto": [{ wait: "goto", ...lost("b1"), ...throws("page.goto: Target page, context or browser has been closed") }] }), [
  list("l1"), tab("n1"), run("g", navigate), letGo("goto"), list("l2"),
]);
await play("a browser lost while a context is made", slowContext, [
  list("l1"), tab("n1"), set({ "b1.isConnected": [value(false)] }), emit("b1", "disconnected"), letGo("context"), list("l2"),
]);
await play("another browser's binding", world(), [list("l1"), tab("n1", { browser: "cdp:other" }), tab("n2", { generation: 2 }), tab("n3", { generation: 0 })]);

// The abort.
await play("the end of the turn cancels a navigation", slowGoto, [
  list("l"), tab("n"), run("g", navigate, { turn: "t1" }), turnEnded("e0", "a", "t2"), turnEnded("e1", "b", "t1"), turnEnded("e2", "a"), turnEnded("e3", "a", "t1"),
  letGo("goto"), run("t", { method: "list" }),
]);
await play("the end of a turn without an id", slowGoto, [list("l"), tab("n"), run("g", navigate), turnEnded("e", "a")]);
await play("the signal cancels a navigation", slowGoto, [list("l"), tab("n"), run("g", navigate, { signal: "s" }), abort("s")]);
await play("a cancelled question has no side effect", world({ "p1.title": [value("one"), { wait: "title", value: "two" }] }), [
  list("l"), tab("n"), run("q", { method: "getState" }, { signal: "s" }), abort("s"), letGo("title"),
]);
await play("a command cancelled before it is sent", world(), [list("l"), tab("n"), abort("s"), run("g", navigate, { signal: "s" })]);
await play("a command cancelled while the context is made", slowContext, [list("l"), run("g", navigate, { signal: "s" }), abort("s"), letGo("context")]);
await play("a command cancelled while the browser starts", world({ "chromium.launch": [{ object: "b1" }, { wait: "again", object: "b2" }] }), [
  list("l"), closeSession("c", "z"), run("g", navigate, { signal: "s" }), abort("s"), letGo("again"), tab("n"),
]);
await play("the end of a session cancels its commands", slowGoto, [list("l"), tab("n"), tab("m", { session: "b" }), run("g", navigate), closeSession("c"), letGo("goto")]);
await play("the shutdown cancels all commands", slowGoto, [list("l"), tab("n"), run("g", navigate), close("x"), letGo("goto")]);
await play("a timeout is no cancellation", world({ "p1.goto": [throws("navigation timed out", "TimeoutError")] }), [list("l"), tab("n"), run("g", navigate)]);
await play("two commands of one session at once", world({ "p1.goto": [{ wait: "goto", value: null }] }), [
  list("l"), tab("n"), run("g", navigate), run("q", { method: "getState" }), letGo("goto"),
]);

// The end.
await play("a context that never closes", stuckContext, [list("l"), tab("n"), tab("m", { session: "b" }), close("x"), close("y"), tick(1499), tick(1)]);
await play("a session whose context never closes", stuckContext, [list("l"), tab("n"), closeSession("c"), tick(1500)]);
await play("a browser that never closes", stuckBrowser, [list("l"), close("x"), tick(1499), tick(1)]);
await play("closes that fail", world({ "c1.close": [throws("no close")], "b1.close": [throws("no close either")] }), [list("l"), tab("n"), close("x")]);
await play("a browser that is gone is not closed", world(), [list("l"), tab("n"), set({ "b1.isConnected": [value(false)] }), close("x")]);
for (const [closeTimeoutMs, first, second] of [[20, 19, 1], [20.9, 19, 1], [0, 0, 1], [-5, 0, 1], [0.5, 0, 1]]) {
  await play(`a limit of ${closeTimeoutMs}`, stuckBrowser, [list("l"), close("x"), tick(first), tick(second)], { closeTimeoutMs });
}

// Every command that this file answers itself, and the meta of the result.
await play("the tabs", world(), [
  list("l"), run("t0", { method: "list" }), tab("n1"), tab("n2"), run("t1", { method: "list" }), run("a1", { method: "activateTab", tabId: "tab:1" }),
  run("a2", { method: "activateTab", tabId: "tab:9" }), run("s1", { method: "getState" }), run("s2", { method: "getState", tabId: "tab:2" }),
  run("s3", { method: "getState", tabId: "tab:9" }), run("s4", { method: "getState", tabId: "" }), run("c1", { method: "close", tabId: "tab:1" }), run("c2", { method: "close" }), run("t2", { method: "list" }),
]);
await play("a question to an empty session", world(), [list("l"), run("s", { method: "getState" }), run("t", { method: "list" })]);
await play("the size of the page", world(), [
  list("l"), tab("n"), run("v1", { method: "browserViewportSet", width: 400, height: 300.5 }), run("v2", { method: "browserViewportSet", tabId: "tab:1", width: 1, height: 2 }),
  run("v3", { method: "browserViewportReset" }), run("v4", { method: "browserViewportReset", tabId: "tab:9" }),
]);
const dialog = (type, more = {}) => ({ "d.type": [value(type)], "d.message": [value("Really?")], "d.defaultValue": [value("")], "d.accept": [{}], "d.dismiss": [{}], ...more });
const shown = [list("l"), tab("n"), emit("p1", "dialog", { object: "d" }), run("g", { method: "getDialog" })];
for (const type of ["alert", "confirm", "prompt", "beforeunload", "other"]) await play(`a dialog: ${type}`, world(dialog(type)), shown);
await play("a dialog with a default", world(dialog("prompt", { "d.defaultValue": [value("yes")] })), shown);
await play("the answers to dialogs", world(dialog("prompt")), [
  ...shown.slice(0, 2), run("g0", { method: "getDialog" }), run("h0", { method: "handleDialog", accept: true }), ...shown.slice(2),
  run("h1", { method: "handleDialog", accept: true, promptText: "text" }), run("g1", { method: "getDialog", tabId: "tab:1" }), emit("p1", "dialog", { object: "d" }),
  run("h2", { method: "handleDialog", tabId: "tab:1", accept: false }), emit("p1", "dialog", { object: "d" }), run("h3", { method: "handleDialog", accept: true }),
  run("h4", { method: "handleDialog", accept: true }), run("h5", { method: "handleDialog", tabId: "tab:9", accept: true }),
]);
await play("a dialog that cannot be answered", world(dialog("prompt", { "d.accept": [throws("No answer"), {}] })), [
  ...shown, run("h1", { method: "handleDialog", accept: true }), run("h2", { method: "handleDialog", accept: true }),
]);
await play("what a managed browser has not", world(), [
  list("l"), tab("n"),
  ...[
    { method: "nameSession", name: "x" }, { method: "listUserTabs" }, { method: "browserVisibilityGet" }, { method: "browserVisibilitySet", visible: true },
    { method: "capabilities" }, { method: "claimTab", tabId: "tab:1" }, { method: "finalize" }, { method: "finalizeTabs", keep: [] },
    { method: "markDeliverable", tabId: "tab:1" }, { method: "markHandoff", tabId: "tab:1" }, { method: "turnEnded" }, { method: "closeSession" },
    { method: "cancelRequest", requestId: "r" },
  ].map((command, index) => run(`u${index}`, command)),
]);
await play("a page that is refused", world(), [list("l"), run("g", { method: "navigate", url: "file:///etc/x" })]);
await play("the time a command takes", slowGoto, [list("l"), tab("n"), run("g", navigate), tick(37), letGo("goto"), run("h", navigate, { signal: "s" })]);

writeFileSync(`${here}/browser_index_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_index_probe: ${lines.length} rows, ${lines.reduce((sum, line) => sum + (JSON.parse(line).steps?.length ?? 0), 0)} steps`);
