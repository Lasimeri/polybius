// Lane t18 run 39, step c1: the colours of code in the three languages the original's terminal library
// has a parser for. The samples stand in code_samples.ts.
//   pattern  one for each pattern of a language's highlight query: {language, at (its number), line (in
//            the query's file), text, reached: [[group, node, the first sample that gives it]],
//            missing: the groups, and the nodes of a list that is captured as a whole, no sample gives}
//   code     {language, name, text, highlights: [start, end, group, number of the pattern] in the order
//            of the worker's answer, tree: the syntax tree}
//   cut      the same without the tree, for beginnings of the whole samples: code while it is written
//   pane     `ContentPane` with a message that is the code block of the sample, 100 columns wide: the
//            stages "settled" (the worker's answers held back) and "answered", rows and colours
// Writes lanes/t18/code_colors_probe.out. With "cover" as argument it writes nothing and names what the
// samples do not reach.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/code_colors_probe.ts [cover]
import "./home_guard.ts";
import { samples } from "./code_samples.ts";
import { TreeSitterClient } from "./highlighter.ts";
import { React } from "./react_probe.ts";
import { ask, queryOf, treeOf } from "./syntax.ts";
import { hosts, record, stagesOf } from "./transcript_frames.ts";
type Any = any;
const { act } = React as Any;
const cover = process.argv[2] === "cover";
const { out, write } = record("code_colors_probe");

/** The nodes of the lists `[...] @group` in a pattern, and its groups. */
const wanted = (pattern: string) => {
  const text = pattern.replace(/\(#(?:[^()"]|"(?:[^"\\]|\\.)*")*\)/g, "");
  const strings: string[] = [];
  const bare = text.replace(/"((?:[^"\\]|\\.)*)"/g, (_, one) => { strings.push(one); return `<${strings.length - 1}>`; });
  const nodes = [...bare.matchAll(/\[([^\[\]]*)\]\s*@/g)].flatMap((list) =>
    [...list[1].matchAll(/<(\d+)>|\((\w+)\)/g)].map((one) => (one[1] ? strings[Number(one[1])] : one[2])));
  return { nodes, groups: [...new Set([...bare.matchAll(/@([\w.]+)/g)].map((one) => one[1]))] };
};

const sorted = (all: Any[]) => all.map((one, at) => [one, at]).sort(([a, i], [b, j]) => a[0] - b[0] || i - j).map(([one]) => one);
const colored = async (language: string, text: string, captures: Any): Promise<Any[]> => {
  const answer = await ask(text, language);
  const own = sorted(captures(text));
  const same = answer.length === own.length && answer.every((one, at) => one[0] === own[at][0] && one[1] === own[at][1] && one[2] === own[at][2]);
  if (!same) throw new Error(`${language}: the worker answers other highlights than the query`);
  return own;
};

let missed = 0;
for (const language of ["typescript", "javascript", "zig"]) {
  const { patterns, captures, nodeCaptures } = await queryOf(language);
  const own = samples.filter((one) => one[0] === language);
  const reached = patterns.map(() => new Map<string, string>());
  for (const [, name, text] of own) {
    for (const [group, node, at] of nodeCaptures(text)) {
      const key = JSON.stringify([group, node]);
      if (!reached[at].has(key)) reached[at].set(key, name);
    }
  }
  for (const { at, line, text } of patterns) {
    const found = [...reached[at]].map(([key, name]) => [...JSON.parse(key), name]);
    const { nodes, groups } = wanted(text);
    const missing = [
      ...groups.filter((group) => !found.some((one) => one[0] === group)).map((group) => `@${group}`),
      ...nodes.filter((node) => !found.some((one) => one[1] === node)),
    ];
    missed += missing.length;
    if (cover && missing.length) console.log(`${language} ${line}: ${missing.join(" ")}`);
    out("pattern", { language, at, line, text, reached: found, missing });
  }
  if (cover) continue;
  for (const [, name, text] of own) {
    out("code", { language, name, text, highlights: await colored(language, text, captures), tree: await treeOf(text, language) });
  }
  for (const [, name, text] of own.filter((one) => one[1].startsWith("whole"))) {
    for (let end = 7; end < text.length; end += 23) {
      out("cut", { language, name, text: text.slice(0, end), highlights: await colored(language, text.slice(0, end), captures) });
    }
  }
}
if (cover) {
  console.log(`${samples.length} samples, ${missed} not reached`);
  process.exit(0);
}

let open: () => void = () => {};
let gate: Promise<void> = Promise.resolve();
const once = TreeSitterClient.prototype.highlightOnce;
let held = 0;
TreeSitterClient.prototype.highlightOnce = async function (content: string, filetype: string) {
  held += 1;
  try {
    const answer = await once.call(this, content, filetype);
    await gate;
    return answer;
  } finally {
    held -= 1;
  }
};
const closeGate = () => { gate = new Promise((done) => { open = done; }); };
for (const [language, name, text] of samples) {
  const messages = [{ role: "agent", content: "", parts: [{ type: "text", text: `\`\`\`${language}\n${text}\n\`\`\`` }] }];
  const height = text.split("\n").length + 8;
  for (const [host, given, element] of hosts(messages, 100)) {
    if (host !== "pane") continue;
    let left = -1;
    const stages = await stagesOf(() => { closeGate(); return element(); }, 100, height, { colors: true, steps: [
      { name: "answered", run: async () => { await act(async () => { open(); }); return true; } },
      { name: "read", run: async () => { left = held; return false; } },
    ] });
    if (left !== 0) throw new Error(`${language}, ${name}: ${left} questions without an answer`);
    out(host, { key: `${language}, ${name}`, ...given, width: 100, height, stages });
  }
}
write();
process.exit(0);
