// Lane t18 run 33: draws one element of the original alone in a column over the whole screen, by the
// original's own renderer, for the probes of the parts of a transcript. Import home_guard.ts first.
//   draw       the stages of one screen: after it settled, then after each step
//   stagesOf   the same with a second drawing: where the thumb of the scroll bar hangs on what the box
//              showed before, a stage holds the rows without that past as `fresh`
//   hosts      the two components that draw a transcript, around these messages
//   record     collects "label<TAB>json" lines, non-ASCII as \u escapes, and writes them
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
export const copy = getZCodeCopy("en-US").tui;

/** The scroll box in the tree of the renderer, if there is one. */
const scrollBox = (node: Any): Any => node.verticalScrollBar ? node : node.getChildren().map(scrollBox).find(Boolean);

/** What a step does with the screen before the next stage is taken; false ends the stages. */
export type Step = { name: string; run: (view: Any, rows: string[]) => Promise<boolean> };
/** `first`: a stage of the very first paint too, before the highlighter answers. */
export type Drawing = {
  colors?: boolean; first?: boolean; steps?: Step[];
  /** The rows of the screen at the start; it gets `height` rows once it has settled. */
  startHeight?: number;
};

export const draw = async (element: Any, width: number, height: number, { colors, first, steps, startHeight }: Drawing = {}, fresh = false): Promise<Any[]> => {
  const screen = React.createElement("box", { style: { flexDirection: "column", height: "100%", width: "100%" } }, element);
  let view: Any;
  await act(async () => { view = await testRender(screen, { width, height: startHeight ?? height }); await view.renderOnce(); });
  const withoutPast = async () => {
    const box = fresh && scrollBox(view.renderer.root);
    if (!box) return;
    box.verticalScrollBar.slider.viewPortSize = box.viewport.height;
    await act(async () => { await view.renderOnce(); });
  };
  /** At least three paints, and on until the highlighter owed no answer after two paints in a row. */
  const settle = async () => {
    for (let i = 0, quiet = 0; i < 3 || quiet < 2; i++) {
      if (i > 600) throw new Error("the highlighter does not answer");
      await act(async () => { await new Promise((done) => setTimeout(done, 15)); await view.renderOnce(); });
      quiet = waiting() === 0 ? quiet + 1 : 0;
    }
    await withoutPast();
  };
  const rows = (): string[] => view.captureCharFrame().split("\n").map((row: string) => row.trimEnd()).slice(0, height);
  const stage = (name: string) => ({
    name,
    rows: rows(),
    ...(colors ? { colors: view.captureSpans().lines.slice(0, height).map((line: Any) => line.spans.map((span: Any) => [span.width, span.fg.toInts(), span.bg.toInts(), span.attributes])) } : {}),
  });
  const stages: Any[] = [];
  if (first) {
    await withoutPast();
    stages.push(stage("first"));
  }
  await settle();
  if (startHeight) {
    await act(async () => { view.resize(width, height); });
    await settle();
  }
  stages.push(stage("settled"));
  for (const step of steps ?? []) {
    if (!await step.run(view, rows())) break;
    await settle();
    stages.push(stage(step.name));
  }
  await act(async () => { view.renderer.destroy(); });
  return stages;
};

export const stagesOf = async (element: () => Any, width: number, height: number, drawing: Drawing = {}): Promise<Any[]> => {
  const stages = await draw(element(), width, height, drawing);
  const fresh = await draw(element(), width, height, { ...drawing, colors: false }, true);
  if (stages.length !== fresh.length) throw new Error("another number of stages");
  return stages.map((stage, at) => JSON.stringify(stage.rows) === JSON.stringify(fresh[at].rows) ? stage : { ...stage, fresh: fresh[at].rows });
};

const item = { childSessionId: "sess_child", subagentType: "Explore", title: "Look around", status: "running" };
/** `[label, what the record holds beside the stages, the element]` for `ContentPane` and `SubagentView`. */
export const hosts = (messages: Any[], width: number, more: Any = {}): [string, Any, () => Any][] => {
  const transcript = { messages, liveModelText: "" };
  const controller = { loading: false, transcript, selected: item, item, back() {}, open() {} };
  return [
    ["pane", { messages }, () => React.createElement(ContentPane, { copy, focused: true, messages, terminalWidth: width, ...more })],
    ["subagent", { item, transcript }, () => React.createElement(SubagentView, { controller, copy, contentWidth: width, pendingMain: false })],
  ];
};

export const record = (name: string) => {
  const lines: string[] = [];
  const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
  return {
    out: (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`),
    write: () => {
      writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/${name}.out`, `${lines.join("\n")}\n`);
      const values = lines.map((line) => JSON.parse(line.slice(line.indexOf("\t") + 1)));
      const stages = values.reduce((sum, value) => sum + (value.stages?.length ?? 1), 0);
      console.log(`${name}: ${lines.length} lines, ${stages} screens, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
    },
  };
};
