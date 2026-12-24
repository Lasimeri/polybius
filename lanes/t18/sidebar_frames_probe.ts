// Lane t18 run 30, part (e1): the sidebar of the original drawn by its own test renderer.
//   sidebar   `Sidebar` alone: the states of the `sidebar` lines of tui_helpers_probe.out and two
//             with texts wider than their rows; label, state, more, the screen's height, the rows
//   section   `SubagentsSection` alone: the cases of the `section` lines of subagent_view_probe.out
//             (the fold of the ended ones is opened by a click); the case, the rows
// The screen is 42 columns wide (the sidebar) or 40 (what is in it). Every row is recorded.
// Writes lanes/t18/sidebar_frames_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes), read
// by the tests of crates/zc-tui/src/app_sidebar.rs and app_sidebar_subagents.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/sidebar_frames_probe.ts [OUT]
import "./home_guard.ts";
import { readFileSync, writeFileSync } from "node:fs";
import { React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { testRender } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-react/test-utils.js`);
const { Sidebar } = await import(`${TUI}/src/app-sidebar.tsx`);
const { SubagentsSection } = await import(`${TUI}/src/app-sidebar-subagents.tsx`);
const { getZCodeCopy } = await import(`${TUI}/node_modules/@zcode/i18n`);
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;
const copy = getZCodeCopy("en-US").tui;
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);
/** The lines of a record; its invented home directory is written as another one, so that no line looks like a path of a machine. */
const recorded = (name: string, label: string): Any[] => readFileSync(`${import.meta.dir}/${name}`, "utf8").replaceAll("/home/", "/work/").split("\n").filter((line) => line.startsWith(`${label}\t`)).map((line) => JSON.parse(line.slice(label.length + 1)));

const draw = async (element: Any, direction: string, width: number, height: number, clicked?: string): Promise<string[]> => {
  const screen = React.createElement("box", { style: { flexDirection: direction, height: "100%", width: "100%" } }, element);
  let view: Any;
  await act(async () => { view = await testRender(screen, { width, height }); await view.renderOnce(); });
  const settle = async () => { for (let i = 0; i < 3; i++) await act(async () => { await view.renderOnce(); }); };
  const rows = () => view.captureCharFrame().split("\n").map((row: string) => row.trimEnd()).slice(0, height);
  await settle();
  if (clicked) {
    const find = () => rows().findIndex((row: string) => row.includes(clicked));
    const wheel = async (to: string) => { await act(async () => { await view.mockMouse.scroll(2, 3, to); }); await settle(); };
    // The row can lie below what the list shows; after the click the list is back at its top.
    for (let i = 0; i < 20 && find() < 0; i++) await wheel("down");
    if (find() < 0) throw new Error(`no row with ${clicked}`);
    await act(async () => { await view.mockMouse.click(2, find()); });
    await settle();
    for (let i = 0; i < 20; i++) await wheel("up");
  }
  const found = rows();
  await act(async () => { view.renderer.destroy(); });
  return found;
};

// Of a draft the sidebar shows the length alone: a plain word of the same four units stands for it.
const cases = recorded("tui_helpers_probe.out", "sidebar").map(({ label, state, more }) => ({ label, state: { ...state, draft: state.draft ? "word" : "" }, more }));
const plain = cases.find((one) => one.label === "plain")!;
const long = "a-name-that-is-longer-than-every-row-of-the-sidebar-can-ever-be";
cases.push({ label: "long version", state: plain.state, more: { version: long } });
cases.push({ label: "long error", state: { ...plain.state, mcpStatus: { loading: false, servers: {}, error: `The list of ${long} is gone.` } }, more: {} });
for (const one of cases) for (const height of [70, 40, 16]) {
  const element = React.createElement(Sidebar, { ...one.state, ...one.more, copy });
  out("sidebar", { ...one, height, rows: await draw(element, "row", 42, height) });
}

for (const { output: _, ...one } of recorded("subagent_view_probe.out", "section")) {
  const none = { revision: 1, childSessionIds: [], running: [], ended: { total: 0, items: [] } };
  const controller = { directory: one.directory ?? none, ...(one.directory ? {} : { directoryError: "no" }), selected: one.selected ?? undefined, loading: false, back() {}, open() {}, loadMore() {} };
  const element = React.createElement(SubagentsSection, { controller, copy, expanded: one.expanded, onToggle() {}, onOpen() {} });
  out("section", { ...one, rows: await draw(element, "column", 40, one.terminalHeight, one.endedOpen ? "Ended" : undefined) });
}

writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/sidebar_frames_probe.out`, `${lines.join("\n")}\n`);
console.log(`sidebar_frames_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
