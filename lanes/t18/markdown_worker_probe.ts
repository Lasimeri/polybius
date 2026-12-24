// Lane t18 run 25, item 3: why an agent's Markdown text was missing in the frames of
// app_view_probe.ts. `MarkdownText` of the original under the test renderer, and what the terminal
// library's highlighter answers meanwhile: first with the library's own worker under bun, then
// with the web worker of ./highlighter.ts.
//   text    {worker, case, after, screen}: the screen after so many paints
//   worker  {worker, case, answers, waiting}: the answers of the highlighter, and how many
//           questions still have none
// Writes lanes/t18/markdown_worker_probe.out (ASCII).
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/markdown_worker_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { answers, useWebWorker, waiting } from "./highlighter.ts";
import { React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { testRender } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-react/test-utils.js`);
const { MarkdownText } = await import(`${TUI}/src/app-markdown.tsx`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);

for (const worker of ["the library's", "a web worker"]) {
  if (worker === "a web worker") useWebWorker();
  for (const [name, contents] of [["drawn once", ["Some *text*."]], ["changed later", ["Some", "Some *text*."]]] as [string, string[]][]) {
    answers.length = 0;
    const before = waiting();
    let view: Any;
    let change: Any;
    const Text = () => {
      const [content, set] = (React as Any).useState(contents[0]);
      change = set;
      return React.createElement(MarkdownText, { content });
    };
    const say = (after: string) =>
      out("text", { worker, case: name, after, screen: view.captureCharFrame().split("\n").map((row: string) => row.trimEnd()).filter(Boolean) });
    const rounds = async (count: number) => {
      for (let i = 0; i < count; i++) await act(async () => { await new Promise((done) => setTimeout(done, 30)); await view.renderOnce(); });
    };
    await act(async () => { view = await testRender(React.createElement(Text), { height: 6, width: 40 }); await view.renderOnce(); });
    say("the first paint");
    await rounds(100);
    say("3 s");
    if (contents.length > 1) {
      await act(async () => { change(contents[1]); });
      await rounds(100);
      say("a change and 3 s");
    }
    out("worker", { worker, case: name, answers: [...answers], waiting: waiting() - before });
    await act(async () => { view.renderer.destroy(); });
  }
}
writeFileSync(`${import.meta.dir}/markdown_worker_probe.out`, `${lines.join("\n")}\n`);
console.log(`${lines.length} lines written`);
process.exit(0);
