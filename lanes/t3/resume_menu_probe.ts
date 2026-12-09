// Lane t3, the `/resume` menu (the user's order of 2026-12-02): how the original's TUI lets the
// user pick a session. The CLI's command center answers `/resume` without an argument with
// `buildSessionSelection(listSessions())` (cli/src/command-center/create.ts, selections.ts); the
// probe hands TuiApp exactly that answer for placeholder sessions (seven, then none) and drives
// its keys and mouse under opentui's test renderer (lanes/t3/child_view_probe.ts technique).
// Printed: every prompt the TUI submits, the CLI's parse of `--resume` without a value, and the
// frames (to <base>/frames.txt as `<label>|<row>|<text>`, blank rows left out).
// Run: env -i HOME=$PWD/lanes/t3/scratch/resume-menu-probe/home PATH=$PATH TERM=dumb ./x js lanes/t3/resume_menu_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const React = (await import(`${ROOT}/node_modules/react/index.js`)).default;
const { act } = await import(`${ROOT}/node_modules/react/index.js`);
const { testRender } = await import(`${ROOT}/node_modules/@mbears/opentui-react/test-utils.js`);
const { TuiApp } = await import(`${R}/tui/src/app.tsx`);
const { buildSessionSelection } = await import(`${R}/cli/src/command-center/selections.ts`);
const { parseGlobalArgs } = await import(`${R}/cli/src/arguments.ts`);
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const base = `${process.cwd()}/lanes/t3/scratch/resume-menu-probe`;
const home = process.env.HOME ?? "";
if (!home.startsWith(base)) throw new Error(`HOME must be under ${base}`);
mkdirSync(home, { recursive: true });
const project = `${base}/project`;
mkdirSync(project, { recursive: true });
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

// `--resume` without a value, and with one (the CLI's own parser).
for (const argv of [["--resume"], ["--resume", "sess_x"], ["--continue"]]) {
  try {
    const parsed = parseGlobalArgs(argv) as { values: Record<string, unknown> };
    out(`ARGS ${argv.join(" ")}`, parsed.values);
  } catch (error) {
    out(`ARGS ${argv.join(" ")}`, { error: (error as Error).message });
  }
}

// Placeholder sessions, newest first (listZCodeSessions' order), one a fork.
const titles = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta"];
const sessions = titles.map((title, index) => ({
  directory: project,
  id: `sess_probe_${String(index + 1).padStart(2, "0")}_${title}`,
  parentId: index === 3 ? "sess_probe_01_alpha" : undefined,
  title,
  updatedAt: Date.UTC(2026, 11, 2, 12, 0 - index * 7),
}));
let list = sessions;
const submitted: string[] = [];
const submitPrompt = async (prompt: string | { text: string }) => {
  const text = typeof prompt === "string" ? prompt : prompt.text;
  submitted.push(text);
  out("SUBMIT", text);
  if (text === "/resume")
    return { response: "Select a session to resume.", selection: buildSessionSelection(list) };
  return { response: `answered ${text}` };
};

type View = Awaited<ReturnType<typeof testRender>>;
const frames: string[] = [];
let last = "";
const mask = (s: string) => s.replaceAll(base, "<base>");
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
const settle = async (view: View, ms = 120) => {
  for (let i = 0; i < ms / 10; i++)
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 10));
      await view.renderOnce();
    });
};
const watchdog = setTimeout(() => {
  console.log("WATCHDOG");
  process.exit(2);
}, 60_000);
const render = async () => {
  const options = {
    initialMode: "build",
    noColor: true,
    stderr: process.stderr,
    stdin: process.stdin,
    stdout: process.stdout,
    workspaceDirectory: project,
    setMode: async (mode: string) => ({ mode }),
    submitPrompt,
  };
  let view!: View;
  await act(async () => {
    view = await testRender(
      React.createElement(TuiApp, { copySelection: async () => ({ kind: "empty" }), hasCopyableSelection: () => false, onExit: () => undefined, options }),
      { height: 34, width: 100, kittyKeyboard: true, otherModifiersMode: true },
    );
    await view.renderOnce();
  });
  return view;
};
const type = async (view: View, text: string) => {
  await act(async () => {
    await view.mockInput.typeText(text);
  });
  await settle(view, 60);
};
const press = async (view: View, key: string, times = 1, modifiers?: { ctrl?: boolean }) => {
  for (let i = 0; i < times; i++) {
    await act(async () => {
      if (key === "enter") view.mockInput.pressEnter();
      else if (key === "escape") view.mockInput.pressEscape();
      else if (key === "backspace") view.mockInput.pressBackspace();
      else if (key === "up" || key === "down") view.mockInput.pressArrow(key);
      else view.mockInput.pressKey(key, modifiers);
    });
    await settle(view, 40);
  }
};
const open = async (view: View) => {
  await type(view, "/resume");
  await press(view, "enter");
  await settle(view, 200);
};

const view = await render();
await open(view);
await frame(view, "P1.open");
await press(view, "down", 2);
await frame(view, "P2.third");
await press(view, "down", 4);
await frame(view, "P3.seventh");
await press(view, "down", 1);
await frame(view, "P3b.past-the-end");
await type(view, "ta");
await frame(view, "P4.filter-ta");
await press(view, "u", 1, { ctrl: true });
await frame(view, "P4b.ctrl-u");
await type(view, "zzz");
await frame(view, "P4c.no-match");
await press(view, "enter");
await frame(view, "P4d.enter-no-match");
await press(view, "backspace", 3);
await frame(view, "P4e.backspaced");
await press(view, "escape");
await frame(view, "P5.escaped");
await open(view);
await frame(view, "P5b.reopened");
// A click on the fourth row: does the mouse move or choose?
const rows = last.split("\n");
const y = rows.findIndex((line) => line.includes("delta"));
const x = y >= 0 ? rows[y]!.indexOf("delta") : -1;
out("CLICK.at", { x, y });
if (y >= 0) {
  await act(async () => {
    await view.mockMouse.click(x, y);
  });
  await settle(view, 150);
}
await frame(view, "P6.after-click");
out("SUBMITTED.after-click", submitted.slice());
await press(view, "down", 2);
await press(view, "enter");
await settle(view, 200);
await frame(view, "P7.entered");
out("SUBMITTED", submitted.slice());
// The empty case.
list = [];
await open(view);
await frame(view, "E1.empty");
await press(view, "enter");
await frame(view, "E2.empty-enter");
await press(view, "escape");
await frame(view, "E3.empty-escape");
await act(async () => {
  view.renderer.destroy();
});
clearTimeout(watchdog);
console.log("DONE");
process.exit(0);
