// Probe (lane t5, twelfth run): the pure helpers of runtime/methods/title-generation-sidecar.ts,
// cut out of the original's own source text, type annotations removed by the TypeScript
// compiler's transpiler, and run as they are.
import { readFileSync } from "node:fs";
import ts from "typescript";

const path =
  "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/runtime/methods/title-generation-sidecar.ts";
const source = readFileSync(path, "utf8");
const cut = (name: string) => {
  const start = source.search(new RegExp(`(export )?function ${name}\\(`));
  const end = source.indexOf("\n}\n", start) + 2;
  return source.slice(start, end).replace(/^export /, "");
};
const constants = ["MAX_TITLE_INPUT_CHARS", "MAX_TITLE_CHARS", "TITLE_GENERATION_TIMEOUT_MS"]
  .map((name) => source.slice(source.indexOf(`const ${name}`), source.indexOf(";", source.indexOf(`const ${name}`)) + 1))
  .join("\n");
const names = [
  "normalizeTitleInput",
  "cleanGeneratedTitle",
  "parseTitleJson",
  "parseTitleJsonCandidate",
  "extractFencedJson",
  "firstNonEmptyLine",
  "positiveTimeoutMs",
];
const js = ts.transpile(`${constants}\n${names.map(cut).join("\n")}`, {
  target: ts.ScriptTarget.ES2022,
});
const helpers = new Function(`${js}\nreturn { ${names.join(", ")} };`)();

const normalizeInputs = ["  hello \n\t world  ", "", "a".repeat(1300), " x　y "];
for (const input of normalizeInputs) {
  const out = helpers.normalizeTitleInput(input);
  console.log("normalize", JSON.stringify(input.slice(0, 20)), input.length, JSON.stringify(out.slice(0, 40)), out.length);
}
const cleanInputs = [
  '{"title":"Fix the parser"}',
  "<think>hmm</think>\n```json\n{\"title\": \"Port runtime\"}\n```",
  "# \"Refactor login flow.\"\n second line",
  "“Quoted title”。",
  "...",
  "",
  '{"title": 3}',
  "x".repeat(120),
  "  \n\n  Third try:  ",
  "```\n{\"title\":\"Fenced bare\"}\n```",
  "中文标题！",
];
for (const input of cleanInputs) {
  console.log("clean", JSON.stringify(input), JSON.stringify(helpers.cleanGeneratedTitle(input)));
}
const goalSource = readFileSync(path.replace("title-generation-sidecar", "goal-summary-title"), "utf8");
const goalStart = goalSource.indexOf("function fallbackGoalSummaryTitle(");
const goalFn = goalSource.slice(goalStart, goalSource.indexOf("\n}\n", goalStart) + 2);
const goalJs = ts.transpile(
  `const FALLBACK_GOAL_SUMMARY_TITLE_MAX_CHARS = 100;\n${goalFn}`,
  { target: ts.ScriptTarget.ES2022 },
);
const fallbackGoalSummaryTitle = new Function(
  "normalizeTitleInput",
  `${goalJs}\nreturn fallbackGoalSummaryTitle;`,
)(helpers.normalizeTitleInput);
for (const objective of ["   ", "  ship   it ", "y".repeat(150)]) {
  const out = fallbackGoalSummaryTitle(objective);
  console.log("goalFallback", JSON.stringify(objective.slice(0, 12)), JSON.stringify(out), out?.length);
}
for (const value of [undefined, 0, -5, 1500]) {
  console.log("timeout", String(value), helpers.positiveTimeoutMs(value));
}
