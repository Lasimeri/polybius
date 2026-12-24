// Lane t18 run 25, item 1: tui.tsx of the original, `runTuiWithRenderer` on the test renderer of
// its terminal library, and the first lines of `runTui`.
//   terminal   runTui without a terminal: {given, stderr, code}
//   script     {label, given, rows}; a row is {step, trace, state}
// A step is one of: start (the call itself), frame (one paint), theme (the terminal reports its
// mode), load / loadFails (the startup options), detect / detectFails (the answer to the theme
// question), palette / paletteFails (its second question), key (Ctrl+C), select (the selected
// text), copyable, copy (the two calls given to the application), destroy.
// `trace`, in order: ["on" | "once" | "off", event, name of the listener], ["element", component,
// options], ["background", colour], ["frame"], ["load"], ["ask", question, timeout],
// ["subscribed"], ["unsubscribed"] (the application's session events: it is there, it is gone),
// ["clearSelection"], ["write", text], ["gave", result], ["destroy"] (a call of the original).
// `state`: the active theme mode, whether the terminal is gone, what the call came to, and after a
// frame which screen the terminal shows.
// Writes lanes/t18/tui_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes).
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/tui_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { createTestRenderer } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-core/testing.js`);
const { runTui, runTuiWithRenderer } = await import(`${TUI}/src/tui.tsx`);
const { getActiveTuiThemeMode, setActiveTuiThemeMode } = await import(`${TUI}/src/theme/state.ts`);
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;

const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);
const deferred = () => {
  let resolve: Any, reject: Any;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  promise.catch(() => {});
  return { promise, resolve, reject };
};
// The options a component gets: data as it is, a function by its name only.
const shown = (options: Any) =>
  Object.fromEntries(Object.entries(options)
    .filter(([name, value]) => value !== undefined && !["stdin", "stdout", "stderr"].includes(name))
    .map(([name, value]) => [name, typeof value === "function" ? "function" : value]));

for (const [stdin, stdout] of [[false, true], [true, false], [false, false]]) {
  for (const locale of ["en-US", "zh-CN"]) {
    let stderr = "";
    const code = await runTui({
      locale, noColor: true, stdin: { isTTY: stdin }, stdout: { isTTY: stdout },
      stderr: { write: (text: string) => { stderr += text; } }, submitPrompt: async () => ({ response: "" }),
    } as Any);
    out("terminal", { given: { stdin, stdout, locale }, stderr, code });
  }
}

let trace: Any[] = [];
let props: Any;
const createElement = React.createElement;
(React as Any).createElement = (type: Any, given: Any, ...children: Any[]) => {
  if (type?.name === "TuiApp" || type?.name === "TuiStartupScreen") {
    props = given;
    trace.push(["element", type.name, shown(given.options)]);
  }
  return (createElement as Any)(type, given, ...children);
};

async function script(label: string, given: Any, steps: Any[]) {
  trace = [];
  props = undefined;
  setActiveTuiThemeMode("dark");
  const terminal: Any = await createTestRenderer({
    width: 110, height: 32, targetFps: 30, screenMode: "alternate-screen", useThread: false, exitOnCtrlC: false,
  });
  const renderer = terminal.renderer;
  const events = ["frame", "theme_mode", "destroy"];
  const load = deferred(), wait = deferred(), palette = deferred();
  // A paint happens in the step "frame" only.
  renderer.requestRender = () => {};
  renderer.on("frame", () => trace.push(["frame"]));
  for (const name of ["on", "once", "off"]) {
    const real = renderer[name].bind(renderer);
    renderer[name] = (event: string, listener: Any) => {
      if (events.includes(event)) trace.push([name, event, listener.name ?? ""]);
      return real(event, listener);
    };
  }
  const background = renderer.setBackgroundColor.bind(renderer);
  renderer.setBackgroundColor = (color: Any) => { trace.push(["background", color]); return background(color); };
  const destroy = renderer.destroy.bind(renderer);
  let mine = false;
  renderer.destroy = () => { if (!mine) trace.push(["destroy"]); return destroy(); };
  let selected: string | null = null;
  renderer.getSelection = () => (selected === null ? null : { getSelectedText: () => selected });
  renderer.clearSelection = () => { trace.push(["clearSelection"]); selected = null; };
  Object.defineProperty(renderer, "themeMode", { get: () => given.themeMode ?? null, configurable: true });
  renderer.waitForThemeMode = (timeout: number) => { trace.push(["ask", "themeMode", timeout]); return wait.promise; };
  renderer.getPalette = (question: Any) => { trace.push(["ask", "palette", question.size, question.timeout]); return palette.promise; };

  const options: Any = {
    noColor: true, locale: "en-US", stdin: process.stdin, stdout: process.stdout, stderr: process.stderr,
    submitPrompt: async () => ({ response: "" }),
    subscribeSessionEvents: () => { trace.push(["subscribed"]); return () => trace.push(["unsubscribed"]); },
    ...given.options,
  };
  if (given.load) options.loadStartupOptions = () => {
    trace.push(["load"]);
    if (given.load === "throws") throw new Error("thrown at once");
    return load.promise;
  };
  if (given.clipboard) options.writeClipboardText = async (text: string) => {
    trace.push(["write", text]);
    if (given.clipboard === "fails") throw new Error("no clipboard");
  };
  let outcome: Any = null;
  const rows: Any[] = [];
  for (const step of [{ start: true }, ...steps]) {
    trace = [];
    let screen: string | undefined;
    await act(async () => {
      if (step.start) {
        runTuiWithRenderer(options, renderer).then(
          (code: number) => { outcome = { code }; },
          (error: Any) => { outcome = { error: error.message }; },
        );
      }
      if (step.theme) renderer.emit("theme_mode", step.theme);
      if (step.load) load.resolve(step.load);
      if (step.loadFails) load.reject(new Error(step.loadFails));
      if ("detect" in step) wait.resolve(step.detect);
      if (step.detectFails) wait.reject(new Error("no answer"));
      if (step.palette) palette.resolve(step.palette);
      if (step.paletteFails) palette.reject(new Error("no palette"));
      if (step.key) terminal.mockInput.pressCtrlC();
      if ("select" in step) selected = step.select;
      if (step.copyable) trace.push(["gave", props.hasCopyableSelection()]);
      if (step.copy) trace.push(["gave", await props.copySelection()]);
      if (step.destroy) { mine = true; destroy(); }
      if (step.frame) {
        await terminal.renderOnce();
      }
    });
    if (step.frame && !renderer.isDestroyed) {
      const text = terminal.captureCharFrame();
      screen = /Starting ZCode/.test(text) ? "startup" : /Type a prompt/.test(text) ? "app" : "other";
    }
    rows.push({ step, trace, state: { active: getActiveTuiThemeMode(), destroyed: renderer.isDestroyed, outcome, ...(screen ? { screen } : {}) } });
  }
  out("script", { label, given, rows });
  if (!renderer.isDestroyed) await act(async () => { mine = true; destroy(); });
}

const frame = { frame: true }, key = { key: "ctrl+c" }, destroy = { destroy: true };
const directory = { workspaceDirectory: "/work", initialModel: "first/model", theme: "auto" };
await script("nothing to load", { options: directory }, [frame, frame, destroy]);
await script("nothing to load, the application's exit", { options: directory }, [frame, key, key]);
await script("a load", { load: true, options: directory }, [
  frame, frame,
  { load: { initialModel: "second/model", initialThoughtLevel: "high", initialMode: "plan", loginRequired: false, workspaceGitBranch: "main", theme: "light", locale: "en-US",
    slashCommands: [{ name: "one", summary: "One", usage: "/one" }], modelOptions: [{ ref: { providerId: "second", modelId: "model" }, label: "Second", properties: {
      inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false }, outputFormat: { supportsText: true } } }], effortOptions: [{ id: "high", label: "High" }] } },
  frame, frame, key, key,
]);
await script("a load that brings nothing", { load: true, options: directory }, [frame, { load: {} }, frame, destroy]);
await script("a load that fails", { load: true, options: directory }, [frame, { loadFails: "no storage" }, { theme: "light" }]);
await script("a load that throws at once", { load: "throws", options: directory }, [frame]);
await script("gone before the first frame", { load: true, options: directory }, [destroy]);
await script("gone before the load is answered", { load: true, options: directory }, [frame, destroy, { load: { theme: "light" } }]);
await script("gone before the load fails", { load: true, options: directory }, [frame, destroy, { loadFails: "too late" }]);
await script("Ctrl+C before the first frame", { load: true, options: directory }, [key]);
await script("Ctrl+C in the load, answered later", { load: true, options: directory }, [frame, key, { load: { theme: "light" } }]);
await script("Ctrl+C in the load, failed later", { load: true, options: directory }, [frame, key, { loadFails: "too late" }]);
await script("Ctrl+C after the load", { load: true, options: directory }, [frame, { load: {} }, key, frame, key]);
await script("the terminal's mode before the application", { load: true, options: directory }, [
  { theme: "light" }, frame, { theme: "dark" }, { theme: "light" }, { load: {} }, { theme: "dark" }, { theme: "dark" }, destroy, { theme: "light" },
]);
await script("a chosen theme before the application", { load: true, options: { ...directory, theme: "dark" } }, [
  { theme: "light" }, frame, { load: { theme: "auto" } }, { theme: "dark" }, destroy,
]);
await script("the theme of the loaded options", { load: true, options: directory }, [{ theme: "dark" }, frame, { load: { theme: "light" } }, { theme: "dark" }, destroy]);
await script("no theme option", { options: { workspaceDirectory: "/work" } }, [{ theme: "light" }, { theme: "dark" }, destroy]);
await script("the mode is known", { themeMode: "light", options: directory }, [frame, destroy]);
await script("the mode is known at the startup screen", { load: true, themeMode: "light", options: directory }, [frame, { load: {} }, destroy]);
await script("the mode is answered at the startup screen", { load: true, options: directory }, [frame, { detect: "light" }, { load: {} }, destroy]);
await script("the mode is answered late", { options: directory }, [frame, { detect: "light" }, { theme: "dark" }, destroy]);
await script("the mode is answered after the end", { options: directory }, [destroy, { detect: "light" }]);
await script("the colours answer", { options: directory }, [{ detect: null }, { palette: { defaultBackground: "#ffffff", palette: [] } }, destroy]);
await script("the question fails, the colours fail", { options: directory }, [{ detectFails: true }, { paletteFails: true }, destroy]);
await script("the colours answer after the end", { options: directory }, [{ detect: null }, destroy, { palette: { defaultBackground: "#ffffff", palette: [] } }]);
const selections = [
  { copyable: true }, { copy: true },
  { select: "" }, { copyable: true }, { copy: true },
  { select: "  \n " }, { copyable: true }, { copy: true },
  { select: "some text" }, { copyable: true }, { copy: true }, { copyable: true }, destroy,
];
await script("a selection", { clipboard: "writes", options: directory }, selections);
await script("a selection, the clipboard fails", { clipboard: "fails", options: directory }, selections.slice(8));
await script("a selection without a clipboard", { options: directory }, selections.slice(8));

writeFileSync("lanes/t18/tui_probe.out", `${lines.join("\n")}\n`);
console.log(`${lines.length} lines written`);
process.exit(0);
