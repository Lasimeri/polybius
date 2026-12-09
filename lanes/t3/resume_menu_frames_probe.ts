// Lane t3, the `/resume` menu: the original's frames for exactly the sessions the Rust tests make
// (agent_loop `sessions::resume_menu`): root sessions `sess_probe_0N_<title>` titled alpha, beta,
// gamma, delta, epsilon (five) and zeta, eta (seven), newest first, all in one directory. The
// CLI's `buildSessionSelection` answers `/resume` (lanes/t3/resume_menu_probe.ts technique);
// TuiApp runs under opentui's test renderer. The directory is a machine path: every frame row has
// the longest prefix of it (10 characters or more) replaced by as many `#`, so that the Rust test
// can compare its own frame masked the same way. Frames go to <base>/frames.txt as
// `<label>|<row>|<text>` (blank rows left out); submitted prompts are printed.
// Run: env -i HOME=$PWD/lanes/t3/scratch/resume-menu-frames/home PATH=$PATH TERM=dumb ./x js lanes/t3/resume_menu_frames_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const React = (await import(`${ROOT}/node_modules/react/index.js`)).default;
const { act } = await import(`${ROOT}/node_modules/react/index.js`);
const { testRender } = await import(`${ROOT}/node_modules/@mbears/opentui-react/test-utils.js`);
const { TuiApp } = await import(`${R}/tui/src/app.tsx`);
const { buildSessionSelection } = await import(`${R}/cli/src/command-center/selections.ts`);
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const base = `${process.cwd()}/lanes/t3/scratch/resume-menu-frames`;
const home = process.env.HOME ?? "";
if (!home.startsWith(base)) throw new Error(`HOME must be under ${base}`);
mkdirSync(home, { recursive: true });
const project = `${base}/project`;
mkdirSync(project, { recursive: true });
if (project.length <= 31) throw new Error("the directory must be longer than the detail column");
for (const filter of ["ph"]) {
  if (project.toLowerCase().includes(filter)) throw new Error(`the directory contains ${filter}`);
}
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

const titles = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta"];
const sessionsOf = (count: number) =>
  titles.slice(0, count).map((title, index) => ({
    directory: project,
    id: `sess_probe_${String(index + 1).padStart(2, "0")}_${title}`,
    parentId: undefined,
    title,
    updatedAt: Date.UTC(2026, 11, 2, 12, 0 - index * 7),
  }));
let list = sessionsOf(5);
const submitPrompt = async (prompt: string | { text: string }) => {
  const text = typeof prompt === "string" ? prompt : prompt.text;
  out("SUBMIT", text);
  if (text === "/resume")
    return { response: "Select a session to resume.", selection: buildSessionSelection(list) };
  return { response: `answered ${text}` };
};

type View = Awaited<ReturnType<typeof testRender>>;
const frames: string[] = [];
const mask = (line: string) => {
  for (let k = project.length; k >= 10; k--) {
    const prefix = project.slice(0, k);
    if (line.includes(prefix)) return line.replaceAll(prefix, "#".repeat(k));
  }
  return line;
};
const frame = async (view: View, label: string) => {
  await act(async () => {
    await view.renderOnce();
  });
  view
    .captureCharFrame()
    .split("\n")
    .forEach((line: string, row: number) => {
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
}, 90_000);
const render = async (width: number, height: number) => {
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
      React.createElement(TuiApp, {
        copySelection: async () => ({ kind: "empty" }),
        hasCopyableSelection: () => false,
        onExit: () => undefined,
        options,
      }),
      { height, width, kittyKeyboard: true, otherModifiersMode: true },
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
const destroy = async (view: View) => {
  await act(async () => {
    view.renderer.destroy();
  });
};

// A: five sessions, open, Esc, open, Down twice, Enter.
let view = await render(100, 34);
list = sessionsOf(5);
await open(view);
await frame(view, "A1.open");
await press(view, "escape");
await frame(view, "A2.escaped");
await open(view);
await press(view, "down", 2);
await frame(view, "A3.third");
await press(view, "enter");
await settle(view, 200);
await frame(view, "A4.entered");
await destroy(view);

// B: the filter narrows (`ph`: alpha only), Backspace widens (`p`: every id has `probe`), Ctrl+U.
view = await render(100, 34);
await open(view);
await type(view, "ph");
await frame(view, "B1.filter-ph");
await press(view, "backspace");
await frame(view, "B2.backspace-p");
await press(view, "u", 1, { ctrl: true });
await frame(view, "B3.ctrl-u");
await type(view, "zzz");
await frame(view, "B4.no-match");
await press(view, "enter");
await frame(view, "B5.no-match-enter");
await press(view, "escape");
await destroy(view);

// C: seven sessions, the window scrolls once the selection passes row five, and back.
list = sessionsOf(7);
view = await render(100, 34);
await open(view);
await press(view, "down", 6);
await frame(view, "C1.seventh");
await press(view, "down", 1);
await frame(view, "C2.past-the-end");
await press(view, "up", 5);
await frame(view, "C3.second");
await press(view, "escape");
await destroy(view);

// D: no session.
list = [];
view = await render(100, 34);
await open(view);
await frame(view, "D1.empty");
await press(view, "enter");
await frame(view, "D2.empty-enter");
await press(view, "escape");
await frame(view, "D3.empty-escape");
await destroy(view);

// E: a narrow terminal (content width 54): how the prompt, the helper line and the rows fit.
list = sessionsOf(5);
view = await render(60, 34);
await open(view);
await frame(view, "E1.narrow");
await press(view, "escape");
await destroy(view);

clearTimeout(watchdog);
console.log("DONE");
process.exit(0);
