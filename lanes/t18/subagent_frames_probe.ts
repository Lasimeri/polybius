// Lane t18 run 30, part (d): app-subagent-view.tsx of the original, `SubagentView` alone in a column
// over the whole screen, drawn by the original's own test renderer.
//   view   the item, what the controller holds, whether the main conversation waits, the width of the
//          content, the size of the screen, the rows. `key` names the state: loading, error, empty,
//          transcript, live.
// The screen is as wide as the content. Every state is drawn at three widths and two heights.
// Writes lanes/t18/subagent_frames_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes), read
// by the tests of crates/zc-tui/src/app_subagent_view.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/subagent_frames_probe.ts [OUT]
import "./home_guard.ts";
import { useWebWorker, waiting } from "./highlighter.ts";
import { writeFileSync } from "node:fs";
import { React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { testRender } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-react/test-utils.js`);
const { SubagentView } = await import(`${TUI}/src/app-subagent-view.tsx`);
const { getZCodeCopy } = await import(`${TUI}/node_modules/@zcode/i18n`);
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;
useWebWorker();
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);

/** The rows of `element` once the highlighter has owed no answer after two paints in a row. */
const draw = async (element: Any, width: number, height: number): Promise<string[]> => {
  const screen = React.createElement("box", { style: { flexDirection: "column", height: "100%", width: "100%" } }, element);
  let view: Any;
  await act(async () => { view = await testRender(screen, { width, height }); await view.renderOnce(); });
  for (let i = 0, quiet = 0; i < 3 || quiet < 2; i++) {
    if (i > 600) throw new Error("the highlighter does not answer");
    await act(async () => { await new Promise((done) => setTimeout(done, 15)); await view.renderOnce(); });
    quiet = waiting() === 0 ? quiet + 1 : 0;
  }
  const rows = view.captureCharFrame().split("\n").map((row: string) => row.trimEnd()).slice(0, height);
  await act(async () => { view.renderer.destroy(); });
  return rows;
};

const words = "one two three four five six seven eight nine ten";
const running = { childSessionId: "sess_child", subagentType: "Explore", title: "Look around", status: "running" };
const ended = { childSessionId: "sess_ended", subagentType: "Explore", title: `Count ${words}`, status: "failed", endedAt: 1 };
const talk = [{ role: "user", content: "Find the words" }, { role: "agent", content: words }];
const states: Any[] = [
  { key: "loading", item: running, loading: true },
  { key: "error", item: running, error: "gone" },
  { key: "error", item: ended, error: `${words} ${words}` },
  { key: "empty", item: running, transcript: { messages: [], liveModelText: "" } },
  { key: "transcript", item: ended, transcript: { messages: talk, liveModelText: "" } },
  { key: "transcript", item: running, transcript: { messages: [{ role: "system", content: words }, ...talk], liveModelText: "" } },
  { key: "live", item: running, transcript: { messages: talk, liveModelText: "Typing more" } },
];
for (const state of states) for (const pendingMain of [false, true]) for (const width of [94, 40, 20]) for (const height of [24, 12]) {
  const controller = { loading: false, ...state, selected: state.item, back() {}, open() {} };
  const element = React.createElement(SubagentView, { controller, copy: getZCodeCopy("en-US").tui, contentWidth: width, pendingMain });
  out("view", { ...state, pendingMain, width, height, rows: await draw(element, width, height) });
}

writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/subagent_frames_probe.out`, `${lines.join("\n")}\n`);
console.log(`subagent_frames_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
