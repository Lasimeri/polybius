// Lane t18 run 32, part (b): app-thought-components.tsx of the original inside the two components that
// draw a transcript, each alone in a column over the whole screen, by the original's own renderer.
//   pane       `ContentPane` with the messages
//   subagent   `SubagentView` with the messages as the transcript of a running child
// Each line: the state's key, the messages, the size, and the stages: the folded thoughts first, then
// one stage after each click on the row of a thought. `open` holds the number of the thought (counted
// from the end of the transcript) a stage's click went to. At one size the colours stand beside the rows,
// one list per row of [columns, colour of the text, colour of the background, attributes]. `fresh`
// holds the rows with a thumb of the scroll bar that knows nothing of the box's past, where they differ.
// Writes lanes/t18/thought_frames_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes), read
// by the tests of crates/zc-tui/src/app_thought_components.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/thought_frames_probe.ts [OUT]
import "./home_guard.ts";
import { useWebWorker, waiting } from "./highlighter.ts";
import { writeFileSync } from "node:fs";
import { React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { testRender } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-react/test-utils.js`);
const { ContentPane } = await import(`${TUI}/src/app-transcript-components.tsx`);
const { SubagentView } = await import(`${TUI}/src/app-subagent-view.tsx`);
const { getZCodeCopy } = await import(`${TUI}/node_modules/@zcode/i18n`);
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;
useWebWorker();
const copy = getZCodeCopy("en-US").tui;
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);

/** The scroll box of the transcript. */
const scrollBox = (node: Any): Any => node.verticalScrollBar ? node : node.getChildren().map(scrollBox).find(Boolean);

/** The stages of one screen. With `fresh` the thumb of the scroll bar is made without a past: the
 *  slider's own setter gets the viewport once more, now that the content has its height. */
const draw = async (element: Any, width: number, height: number, clicks: number[], colors: boolean, fresh = false): Promise<Any[]> => {
  const screen = React.createElement("box", { style: { flexDirection: "column", height: "100%", width: "100%" } }, element);
  let view: Any;
  await act(async () => { view = await testRender(screen, { width, height }); await view.renderOnce(); });
  /** At least three paints, and on until the highlighter owed no answer after two paints in a row. */
  const settle = async () => {
    for (let i = 0, quiet = 0; i < 3 || quiet < 2; i++) {
      if (i > 600) throw new Error("the highlighter does not answer");
      await act(async () => { await new Promise((done) => setTimeout(done, 15)); await view.renderOnce(); });
      quiet = waiting() === 0 ? quiet + 1 : 0;
    }
    if (!fresh) return;
    const box = scrollBox(view.renderer.root);
    if (!box) throw new Error("no scroll box");
    box.verticalScrollBar.slider.viewPortSize = box.viewport.height;
    await act(async () => { await view.renderOnce(); });
  };
  const rows = () => view.captureCharFrame().split("\n").map((row: string) => row.trimEnd()).slice(0, height);
  const stage = (open?: number) => ({
    ...(open === undefined ? {} : { open }),
    rows: rows(),
    ...(colors ? { colors: view.captureSpans().lines.slice(0, height).map((line: Any) => line.spans.map((span: Any) => [span.width, span.fg.toInts(), span.bg.toInts(), span.attributes])) } : {}),
  });
  await settle();
  const stages = [stage()];
  for (const open of clicks) {
    // The marker rows from the last one up; no other text of a fixture starts with a marker.
    const markers = rows().flatMap((row: string, at: number) => (/^ *[+-]( |$)/.test(row) ? [at] : [])).reverse();
    if (markers[open] === undefined) break;
    await act(async () => { await view.mockMouse.click(2, markers[open]); });
    await settle();
    stages.push(stage(open));
  }
  await act(async () => { view.renderer.destroy(); });
  return stages;
};

/** The stages; where the thumb hangs on the past of its box, `fresh` holds the rows without it. */
const stagesOf = async (element: Any, width: number, height: number, clicks: number[], colors: boolean): Promise<Any[]> => {
  const stages = await draw(element, width, height, clicks, colors);
  const fresh = await draw(element, width, height, clicks, false, true);
  if (stages.length !== fresh.length) throw new Error("another number of stages");
  return stages.map((stage, at) => JSON.stringify(stage.rows) === JSON.stringify(fresh[at].rows) ? stage : { ...stage, fresh: fresh[at].rows });
};

const thought = (text: string, status = "thought") => ({ type: "thought", contentCharCount: text.length, status, text });
const text = (words: string) => ({ type: "text", text: words });
const agent = (...parts: Any[]) => ({ role: "agent", content: "", parts });
const words = "one two three four five six seven eight nine ten";
const marks = `Look at src/main.rs (line 12), then run "make test"; ${words}, and stop.`;
const ask = { role: "user", content: "Find the words" };
const states: Any[] = [
  { key: "alone", messages: [agent(thought(words))], clicks: [0, 0] },
  { key: "first", messages: [ask, agent(thought(words), text("Hello there"))], clicks: [0] },
  { key: "between", messages: [ask, agent(text("Before it"), thought(marks), text(words))], clicks: [0] },
  { key: "last", messages: [ask, agent(text(words), thought(words))], clicks: [0] },
  { key: "thinking", messages: [ask, { ...agent(thought(marks, "thinking")), streaming: true }], clicks: [0] },
  { key: "thinking between", messages: [ask, { ...agent(text("Before it"), thought(words, "thinking"), text("After it")), streaming: true }], clicks: [0] },
  { key: "empty", messages: [agent(thought(""), text("After it"))], clicks: [0] },
  { key: "blank", messages: [agent(thought(" \n\t "), text("After it"))], clicks: [0] },
  { key: "lines", messages: [agent(thought(`\n  First line\n\n    second ${words}\nthird  \n\n`), text("After it"))], clicks: [0] },
  { key: "two", messages: [ask, agent(thought(words), thought("Second"), text("After it"))], clicks: [0, 1] },
  { key: "two messages", messages: [agent(thought("Early words")), ask, agent(text("Before it"), thought(words))], clicks: [1, 0] },
  { key: "user", messages: [{ role: "user", content: "", parts: [text("Mine"), thought(words)] }, agent(text("Answer"))], clicks: [0] },
  { key: "system", messages: [{ role: "system", content: "", parts: [thought(words), text("Note")] }], clicks: [0] },
];
const item = { childSessionId: "sess_child", subagentType: "Explore", title: "Look around", status: "running" };
let colored = 0;
for (const { key, messages, clicks } of states) for (const [width, height] of [[94, 40], [40, 40], [20, 40], [9, 40], [94, 12], [40, 12], [20, 12]]) {
  const colors = width === 40 && height === 40;
  const pane = React.createElement(ContentPane, { copy, focused: true, messages, terminalWidth: width });
  out("pane", { key, messages, width, height, stages: await stagesOf(pane,width, height, clicks, colors) });
  const controller = { loading: false, transcript: { messages, liveModelText: "" }, selected: item, item, back() {}, open() {} };
  const view = React.createElement(SubagentView, { controller, copy, contentWidth: width, pendingMain: false });
  out("subagent", { key, item, transcript: { messages, liveModelText: "" }, width, height, stages: await stagesOf(view,width, height, clicks, colors) });
  if (colors) colored += 2;
}

writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/thought_frames_probe.out`, `${lines.join("\n")}\n`);
const stages = lines.reduce((sum, line) => sum + JSON.parse(line.slice(line.indexOf("\t") + 1)).stages.length, 0);
console.log(`thought_frames_probe: ${lines.length} lines, ${stages} stages, ${colored} lines with colours, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
