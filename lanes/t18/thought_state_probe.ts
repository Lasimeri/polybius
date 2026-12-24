// Lane t18 run 26, item 2: which drawn part an unfolded thought belongs to. `ContentPane` of the
// original (app-transcript-components.tsx) under its test renderer: a thought is clicked, then
// the messages change. The state of `ThoughtTranscriptPartView` is React's, found again by the
// keys on the way to it.
//   thought  {label, rows}; a row is {messages, click, shown}: the messages given (a message is
//            [role, ...parts]; a part is "thought:NAME" or "text:NAME"), the name of the thought
//            clicked after that, and the names whose reasoning is seen then
// Writes lanes/t18/thought_state_probe.out (ASCII), read by app_thought_components.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/thought_state_probe.ts
import "./home_guard.ts";
import { useWebWorker, waiting } from "./highlighter.ts";
import { writeFileSync } from "node:fs";
import { React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { testRender } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-react/test-utils.js`);
const { ContentPane } = await import(`${TUI}/src/app-transcript-components.tsx`);
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;
useWebWorker();
const lines: string[] = [];

type Row = [string, ...string[]];
type Step = { messages: Row[]; click?: string };
const part = (text: string) => {
  const [type, name] = text.split(":");
  return type === "thought" ? { type, status: "thought", text: `Reason ${name}.` } : { type, text: `Text ${name}.` };
};
const message = ([role, ...parts]: Row) => ({ role, content: "", parts: parts.map(part) });

async function script(label: string, steps: Step[]) {
  let view: Any;
  let give: Any;
  const Pane = () => {
    const [messages, set] = (React as Any).useState(steps[0].messages.map(message));
    give = set;
    return React.createElement(ContentPane, { id: "pane", messages, terminalWidth: 60 });
  };
  await act(async () => { view = await testRender(React.createElement(Pane), { height: 60, width: 60 }); await view.renderOnce(); });
  const settle = async () => {
    for (let i = 0, quiet = 0; i < 3 || quiet < 2; i++) {
      if (i > 600) throw new Error(`${label}: the highlighter does not answer`);
      await act(async () => { await new Promise((done) => setTimeout(done, 15)); await view.renderOnce(); });
      quiet = waiting() === 0 ? quiet + 1 : 0;
    }
  };
  const rows: Any[] = [];
  for (const { messages, click } of steps) {
    await act(async () => { give(messages.map(message)); });
    await settle();
    if (click) {
      // The thoughts stand on the screen in the order of the messages.
      const names = messages.flatMap(([, ...parts]) => parts.filter((one) => one.startsWith("thought:")).map((one) => one.slice(8)));
      const screen: string[] = view.captureCharFrame().split("\n");
      const at = screen.flatMap((line, y) => (/^\s*[+-] Thought/.test(line) ? [y] : []));
      if (at.length !== names.length) throw new Error(`${label}: ${at.length} thoughts for ${names.length}`);
      await act(async () => { await view.mockMouse.click(4, at[names.indexOf(click)]); });
      await settle();
    }
    const shown = [...view.captureCharFrame().matchAll(/Reason (\w+)\./g)].map((found: Any) => found[1]);
    rows.push({ messages, click: click ?? null, shown });
  }
  lines.push(`thought\t${JSON.stringify({ label, rows })}`);
  await act(async () => { view.renderer.destroy(); });
}

const two: Row[] = [["agent", "thought:a", "text:b", "thought:c"], ["agent", "thought:d"]];
await script("one of three", [{ messages: two }, { messages: two, click: "a" }, { messages: two, click: "d" }, { messages: two, click: "a" }]);
await script("more follows", [{ messages: two, click: "c" }, { messages: [["agent", "thought:a", "text:b", "thought:c", "text:e"], ["agent", "thought:d"], ["user", "text:f"]] }]);
await script("other text in its place", [{ messages: two, click: "a" }, { messages: [["agent", "thought:z", "text:b", "thought:c"], ["agent", "thought:d"]] }]);
await script("a message before it", [{ messages: two, click: "d" }, { messages: [["agent", "thought:x"], ...two] }]);
await script("a message of another role before it", [{ messages: two, click: "a" }, { messages: [["user", "text:x"], ...two] }, { messages: two }]);
await script("a part before it", [{ messages: two, click: "a" }, { messages: [["agent", "text:x", "thought:a", "thought:c"], ["agent", "thought:d"]] }, { messages: two }]);
await script("gone and back", [{ messages: two, click: "d" }, { messages: [two[0]] }, { messages: two }]);
await script("an empty transcript between", [{ messages: two, click: "a" }, { messages: [] }, { messages: two }]);
await script("a system message with the thought", [{ messages: [["system", "thought:a"]], click: "a" }, { messages: [["agent", "thought:a"]] }]);
writeFileSync(process.argv[2] ?? `${import.meta.dir}/thought_state_probe.out`, `${lines.join("\n")}\n`);
console.log(`thought_state_probe: ${lines.length} lines`);
process.exit(0);
