// Lane t18 run 36, part (a): app-markdown.tsx of the original in an agent's message, drawn by the
// original's own renderer. The terminal library's tree-sitter worker runs as highlighter.ts starts it; its
// answers are the real ones, but they are held back at a gate, so that each screen is taken before AND after.
//   pane       `ContentPane` with the messages; stages "settled" (every answer held back) and "answered"
//   subagent   `SubagentView` with the same messages
//              both: `held` = the questions without an answer at each stage, `boxes` = [x, y, width, height]
//              of each block after the answer, from the corner of its Markdown element
//   text       one for each text, what a port needs without a worker: per Markdown element the lexer's
//              tokens [kind, start, end], the blocks the component made of them (kind, start, end, element,
//              what the element was given; the cells of a table as [text, attributes]), and what was
//              asked: content, file type, highlights [start, end, group, meta], warning, error.
//              `marginBottom` is always null: the library gives no reading of it, `boxes` shows it
//   script     one `ContentPane` whose text grows with the streaming flag, then stands whole without it;
//              for each length a stage with the answers held back and one after them; `reads` = the blocks
//              and boxes after each answer
//   cut        each length of a script drawn alone, streaming, as `pane`: where it differs from the
//              script's stage, the screen hangs on what was shown before
//   style      every group that was answered, with the app's style for it, or null
// `fresh` as in transcript_frames.ts. Writes lanes/t18/markdown_frames_probe.out.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/markdown_frames_probe.ts [OUT]
import "./home_guard.ts";
import { TreeSitterClient } from "./highlighter.ts";
import { React, TUI } from "./react_probe.ts";
import type { Step } from "./transcript_frames.ts";
import { hosts, record, stagesOf } from "./transcript_frames.ts";
type Any = any;
const { act } = React as Any;
const { ContentPane } = await import(`${TUI}/src/app-transcript-components.tsx`);
const { createMarkdownSyntaxStyle } = await import(`${TUI}/src/app-markdown-theme.ts`);
const { activeTuiTheme } = await import(`${TUI}/src/theme/index.ts`);
const { out, write } = record("markdown_frames_probe");

// ---- the gate before the worker's answers ----
let held = 0;
let asked: Any[] = [];
let open: () => void = () => {};
let gate: Promise<void> = Promise.resolve();
const groups = new Set<string>();
const ask = TreeSitterClient.prototype.highlightOnce;
TreeSitterClient.prototype.highlightOnce = async function (content: string, filetype: string) {
  held += 1;
  try {
    const { highlights, warning, error } = await ask.call(this, content, filetype);
    for (const [, , group] of highlights ?? []) groups.add(group);
    if (!asked.some((one) => one.content === content && one.filetype === filetype)) asked.push({ content, filetype, highlights, warning, error });
    await gate;
    return { highlights, warning, error };
  } finally {
    held -= 1;
  }
};
const closeGate = () => { gate = new Promise((done) => { open = done; }); };

// ---- what the component made of a text ----
const elements = (node: Any): Any[] => (node._blockStates ? [node] : node.getChildren().flatMap(elements));
/** The Markdown elements on the screen: [what a text line holds, the boxes of the blocks]. */
const read = (view: Any): [Any, number[][]][] => elements(view.renderer.root).map((element) => {
  const content = element._content;
  let at = 0;
  const starts = new Map<Any, number>();
  const tokens = element._parseState.tokens.map((token: Any) => {
    starts.set(token, at);
    at += token.raw.length;
    return [token.type, starts.get(token), at];
  });
  let end = 0;
  const blocks = element._blockStates.map(({ token, renderable, tableContentCache }: Any) => {
    const start = starts.get(token) ?? content.indexOf(token.raw, end);
    if (start >= 0) end = start + token.raw.length;
    const inner = token.type === "blockquote" ? renderable.getChildren()[0] : renderable;
    return {
      kind: starts.has(token) ? token.type : "joined", start, end, element: renderable.constructor.name,
      given: inner.content && !tableContentCache ? inner.content : undefined, filetype: inner.filetype, lang: token.lang,
      align: token.align, marginBottom: renderable._marginBottom ?? renderable.marginBottom,
      cells: tableContentCache?.content.map((row: Any[]) => row.map((cell) => cell.map((chunk: Any) => [chunk.text, chunk.attributes]))),
    };
  });
  return [{ tokens, blocks }, element._blockStates.map(({ renderable: box }: Any) => [box.x - element.x, box.y - element.y, box.width, box.height])];
});

// ---- the texts ----
const words = "one two three four five six seven eight nine ten";
const long = "a-text-without-any-place-to-break-it-in-forty-columns-or-less";
const wide = "\u4e16\u754c";
const site = "https://example.com/a/b?c=d";
const texts: [string, string][] = [
  ["plain", "Some words"],
  ["emphasis", "An *emphasis* and _another_ in a line, snake_case_name and 2 * 3 * 4"],
  ["strong", "A **strong** and __another__ in a line"],
  ["both", "***all of it*** and **strong with *both* inside** and *thin with **both** inside*"],
  ["struck", "A ~~struck~~ word and ~one tilde~ too, then ~~**strong**~~"],
  ["inline code", "Call `run()` or ``a ` b`` or ` padded ` and **`strong code`** here"],
  ["link", `See [the page](${site}) and [**strong**](${site} "a title") there`],
  ["reference links", `See [the page][ref], [ref][] and [ref], but [no such]\n\n[ref]: ${site} "a title"`],
  ["image", `An ![image of it](${site}) here`],
  ["bare address", `Open ${site} or <${site}> or www.example.com or me@example.com now.`],
  ["code, typescript", "Before\n\n```ts\n// a comment\nimport { a } from \"./a.js\";\nconst count: number = 42;\nexport async function run(name: string): Promise<void> {\n  if (!name) return null;\n  await go(`x ${name}`, true);\n}\n```\n\nAfter"],
  ["code, javascript", "```js\nclass A { #x = /re/g; get() { return this.#x ?? 1.5; } }\n```"],
  ["code, zig", "```zig\nconst std = @import(\"std\"); // it\npub fn main() !void {}\n```"],
  ["code, markdown", "```md\n# A *title*\n- one\n```"],
  ["code without a parser", "Before\n```rust\nfn main() {\n    let a = \"b\";\n}\n```\nAfter"],
  ["code, no language", "Before\n\n```\nfirst *line*\n\n  third\n```\nAfter"],
  ["code, tildes, never closed", "~~~\nopen `code`\n\nto the end"],
  ["code, empty", "Before\n\n```ts\n```\n\nAfter"],
  ["indented code", "Before\n\n    first *line*\n      second\n\nAfter"],
  ["bullets", "- one\n- *two*\n- three `code`"],
  ["bullets, other marks", "* star\n* star\n\n+ plus\n+ plus"],
  ["loose list", "Before\n\n- one\n\n- two\n\n  a second paragraph\n\nAfter"],
  ["nested list", "- one\n  - two\n    - three\n  - four\n- five\n  1. six"],
  ["numbered list", "3. three\n4. four\n10) ten"],
  ["task list", "- [ ] open\n- [x] done\n- [X] done too"],
  ["code in a list", "- one\n\n  ```ts\n  const a = 1;\n  ```\n- two\n  ```\n  plain\n  ```"],
  ["quote and table in a list", "- one\n  > quoted\n- two\n\n  | a | b |\n  |---|---|\n  | 1 | 2 |"],
  ["headings", "# One\n## Two\n### Three\n#### Four\n##### Five\n###### Six\n####### Seven\n#None"],
  ["headings with marks", "# One *thin* and `code` #\n\nText\n\nUnderlined\n===\n\nThe second\n---\nText"],
  ["quote", "Before\n\n> quoted **strong** text\n> second line\nlazy line\n\nAfter"],
  ["quote in a quote", "> outer\n>\n> > inner *thin*\n>\n> outer again"],
  ["blocks in a quote", "> # Title\n> - one\n> - two\n>\n> ```ts\n> const a = 1;\n> ```"],
  ["rules", "Before\n\n---\n\nBetween\n\n***\n___"],
  ["table", "Before\n\n| left | middle | right |\n|:-----|:------:|------:|\n| a | b | c |\n| longer cell | **strong** `code` | 12 |\n| a \\| b | | [page](https://example.com) |\nAfter"],
  ["table, header only", "| a | b |\n|---|---|"],
  ["table, uneven", "a | b\n--- | ---\n1\n1 | 2 | 3"],
  ["digits and punctuation", "1 + 1 = 2; 50% of (a, b) [c] {d} \"e\" 'f' #7 @me $8 ^9 & a/b\\c | ! ? ... -- 1.5"],
  ["soft break", "first line\nsecond line\n  third line"],
  ["hard break", "two blanks  \nnext\\\nlast  "],
  ["two paragraphs", "first\n\nsecond\n\n\n\nthird"],
  ["blank lines around", "\n\nfirst\n\n"],
  ["carriage returns", "first\r\nsecond\r\n\r\n- one\r\n- two"],
  ["tab", "a\tb\n\n-\tone\n\n\tcode after a tab"],
  ["escaped marks", "\\*not thin\\* and \\`not code\\` and \\# and \\[a\\]\\(b\\) and 1\\. and \\a"],
  ["never closed", "an *open mark\n\na **strong one\n\na `code\n\na [link](https://example.com"],
  ["HTML", "<div class=\"a\">\n<b>bold</b>\n</div>\n\nAn <b>inline</b> tag<br>and <!-- a comment --> here"],
  ["entities", "a &lt;b&gt; &amp; &quot;c&quot; &nbsp;d&ensp;e &copy; &#65; & f"],
  ["wide characters", `${wide} *${wide}* **${wide}** \`${wide}\` [${wide}](${site})\n\n- ${wide}\n\n> ${wide}\n\n| ${wide} | b |\n|---|---|\n| a | ${wide}${wide} |`],
  ["empty", ""],
  ["blanks only", "  \n  "],
  ["front matter", "---\ntitle: a\n---\nText"],
  ["blocks in a row", "Text\n# Title\nText\n- one\n- two\n\n> quoted\n\n```\ncode\n```\n| a |\n|---|\n| 1 |\n\n---\n> again\n\n# Title\n\n1. one\n\nText"],
];
/** These are drawn at the narrow and wide sizes too. */
const longTexts: [string, string][] = [
  ["long, paragraph", `Some **${words}** and *${words}* with \`${words}\` and ${long} at [the ${words}](${site}) end`],
  ["long, list", `- ${words} ${words}\n  - ${long}\n    - ${words}\n12. ${words}`],
  ["long, heading and quote", `## ${words} ${words}\n\n> ${words} **${words}** ${long}`],
  ["long, code", `\`\`\`\n${words} ${words}\n${long}${long}\n\`\`\`\n\n\`\`\`ts\nconst text = "${words} ${words}";\n\`\`\``],
  ["long, table", `| name | what it does | ${long} |\n|---|---|--:|\n| a | ${words} ${words} | 1 |\n| ${long} | b | *${words}* |`],
  ["long, many columns", `|${" a |".repeat(12)}\n|${"---|".repeat(12)}\n|${" one two |".repeat(12)}`],
  ["long, wide characters", `${wide.repeat(12)} **${wide.repeat(9)}** a ${wide.repeat(7)}\n\n| ${wide.repeat(5)} | b |\n|---|---|\n| a | ${wide.repeat(8)} |\n\n---`],
];

const text = (value: string) => ({ type: "text", text: value });
const agent = (parts: Any[], more: Any = {}) => ({ role: "agent", content: "", parts, ...more });
const show = async (label: string | undefined, key: string, messages: Any[], width: number, height: number): Promise<Any> => {
  let shown: [Any, number[][]][] = [];
  let left: number[] = [];
  const steps: Step[] = [
    { name: "answered", run: async () => { left = [held]; await act(async () => { open(); }); return true; } },
    { name: "read", run: async (view) => { left.push(held); shown = read(view); return false; } },
  ];
  asked = [];
  for (const [host, given, element] of hosts(messages, width)) {
    if (label ? host !== label : false) continue;
    const stages = await stagesOf(() => { closeGate(); return element(); }, width, height, { colors: true, steps });
    if (left[1] !== 0) throw new Error(`${key}: ${left[1]} questions without an answer`);
    out(host, { key, ...given, width, height, held: left, boxes: shown.map(([, boxes]) => boxes), stages });
  }
  return { elements: shown.map(([made]) => made), asked };
};

for (const [key, value] of [...texts, ...longTexts]) {
  const messages = [agent([text(value)])];
  const made = await show(undefined, key, messages, 94, 24);
  out("text", { key, text: value, ...made });
  await show("pane", key, messages, 40, 24);
}
for (const [key, value] of longTexts) for (const [width, height] of [[121, 30], [20, 40], [9, 60]] as const) await show("pane", key, [agent([text(value)])], width, height);

// ---- where a text stands ----
const mark = "Some *thin* text";
const listed = "- one\n- two";
const places: [string, Any[]][] = [
  ["content without parts", [{ role: "agent", content: mark }, { role: "agent", content: listed }]],
  ["two parts", [{ role: "user", content: mark }, agent([text(mark), text(listed), { type: "text", text: mark, format: "plain" }, text("> quoted")])]],
  ["another role", [{ role: "system", content: mark }, { role: "user", content: "", parts: [text(mark)] }]],
  ["streaming", [agent([text("Some *thin* text\n\n```ts\nconst a = 1;\n```\n\n- one\n- **tw")], { streaming: true })]],
];
for (const [key, messages] of places) for (const [width, height] of [[94, 24], [40, 12]] as const) await show(undefined, key, messages, width, height);

// ---- a text that streams ----
const grown: [string, string, number[]][] = [
  ["marks and a list", "Some **strong** and `code`.\n\n- one\n- *two*\n\nEnd", [6, 10, 15, 22, 27, 30, 33, 41, 46]],
  ["code, a rule and a quote", "Now:\n\n```ts\nconst a = 1;\n```\n\n---\n\n> quoted *thin*\n\nEnd", [5, 8, 11, 17, 24, 28, 31, 34, 39, 50]],
  ["a table", "Now:\n\n| a | b |\n|---|--:|\n| 1 | *two* |\n| 3 | 4 |\n\nEnd", [9, 16, 20, 26, 29, 34, 41, 52]],
];
for (const [key, whole, lengths] of grown) {
  const all = [...lengths, whole.length].map((length) => [agent([text(whole.slice(0, length))], { streaming: true })]);
  all.push([agent([text(whole)])]);
  let change: (messages: Any[]) => void = () => {};
  const Holder = () => {
    const [messages, set] = React.useState(all[0]);
    change = set as Any;
    return React.createElement(ContentPane, hosts(messages as Any[], 40)[0]![2]().props);
  };
  let left: number[] = [];
  let reads: Any[] = [];
  const see = (view: Any) => { left.push(held); reads.push(read(view)); };
  const steps: Step[] = all.flatMap((messages, at): Step[] => [
    ...(at === 0 ? [] : [{ name: `cut ${at}, asked`, run: async (view: Any) => { see(view); closeGate(); await act(async () => { change(messages); }); return true; } }]),
    { name: `cut ${at}, answered`, run: async () => { left.push(held); await act(async () => { open(); }); return true; } },
  ]);
  steps.push({ name: "read", run: async (view) => { see(view); return false; } });
  asked = [];
  const stages = await stagesOf(() => { closeGate(); left = []; reads = []; return React.createElement(Holder); }, 40, 24, { colors: true, steps });
  out("script", { key, text: whole, lengths: [...lengths, whole.length, null], width: 40, height: 24, held: left, reads, asked, stages });
  for (const [at, messages] of all.slice(0, -1).entries()) {
    let alone: number[] = [];
    const cut = await stagesOf(() => { closeGate(); return hosts(messages, 40)[0]![2](); }, 40, 24, { colors: true, steps: [
      { name: "answered", run: async () => { alone = [held]; await act(async () => { open(); }); return true; } },
    ] });
    out("cut", { key, at, messages, width: 40, height: 24, held: [...alone, held], stages: cut });
  }
}

const style = createMarkdownSyntaxStyle(activeTuiTheme());
const styleOf = (name: string) => {
  const found = style.getStyle(name) ?? (name.includes(".") ? style.getStyle(name.split(".")[0]) : undefined);
  return found ? { ...found, fg: found.fg?.toInts(), bg: found.bg?.toInts() } : null;
};
out("style", Object.fromEntries(["default", ...[...groups].sort()].map((name) => [name, styleOf(name)])));

write();
process.exit(0);
