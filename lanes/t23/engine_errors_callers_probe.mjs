// Lane t23 run 28, step B2d: what the original's callers of JSON.parse hand out under real node.
// engine_errors_probe.out holds the engine's own texts; this record holds the texts and values that
// leave safeParseJSON of the AI SDK and the workflow parsers, and two inputs of chat_mcp.rs.
// Run: HOME=<scratch home> /usr/bin/node lanes/t23/engine_errors_callers_probe.mjs
// The wording is that of the node that runs it; every row names it. No network, no file but the record.
import fs from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const OUT = fileURLToPath(new URL("./engine_errors_callers_probe.out", import.meta.url));
if (fs.existsSync(OUT)) throw new Error("the record exists: it is recorded once");
const node = process.version;
if (process.versions.bun) throw new Error("this probe asks node");

const sdkRoot = `${BUILD}/node_modules/@ai-sdk/provider-utils`;
const { safeParseJSON } = createRequire(`${BUILD}/package.json`)("@ai-sdk/provider-utils");
const sdk = JSON.parse(fs.readFileSync(`${sdkRoot}/package.json`, "utf8")).version;
await import("./node_ts_hooks.mjs");
const PARSERS =`${BUILD}/apps/zcode-cli/packages/core/dist/workflow/expert/parsers`;
const { parsePlannerJson } = await import(`${PARSERS}/json.js`);
const critic = await import(`${PARSERS}/critic.js`);
const plannerResult = await import(`${PARSERS}/planner-result.js`);

const MARK = String.fromCharCode(0xfeff);
const u = (hex) => `\\u${hex}`;
const F = "```";
const long = `{"path":"src/main.rs","text":"a long text of a tool call" "more":1}`;

// The inputs of chat_mcp.rs, tests b-user-not-json and j-project-not-json.
const texts = ['{"mcp": {', "nope"];

const sdkInputs = [
  // The inputs of the recorded streams of zc-aisdk.
  "{not json}", '{"content": [', "{bad", '{"choices": [', "not json",
  // Other inputs of a tool call that do not parse.
  "", " ", "{", '{"a":1', '{"a":1,}', '{"a" 1}', "{'a':1}", '{"a":1}{"b":2}', '{"a":"b\nc"}', '{"a":"\\x"}', "undefined", `${MARK}{}`, long,
  // The check after JSON.parse, and texts that only look like it.
  '{"__proto__":{"a":1}}', '{"a":[{"__proto__":1}]}', '{"constructor":{"prototype":1}}', '{"constructor":{"a":1}}', '{"constructor":1}', '"__proto__"', '["__proto__"]',
  `{"${u("005f")}_proto__":1}`, '{"__proto__":1', '{"a":"__proto__","b":2}',
  // Values: the order of the names, a name twice, numbers.
  '{"b":1,"2":2,"1":3}', '{"a":1,"b":2,"a":3}', "[1.0,-0,1e2,12345678901234567890,0.1,1e21]", "null", '"text"', "7", ' {"a":[true,false,null]} ',
];

const plannerInputs = [
  "{bad", "x { nope } y", "  {bad  ", "{", '{"a":1} trailing', `${F}json\n{ nope }\n${F}`, `${F}\n[1,]\n${F}`, `${F}json\nnope\n${F}`, `a ${F}json {"x":1 ${F} b`,
  "text {a:1} trailing", 'text {"a":1} and {"b":2} end', '{"a":\n1,\n}', `Here: {"nodes":[{"id":"n1","title":"a title"},{"id":"n2",]} done`, `${MARK}{"a":1}`,
  '{"b":1,"2":2,"1":3}', '{"n":1.0,"m":-0,"k":1e2}', '{"a":1,"a":2}',
];
const resultInputs = ["{bad", `${F}json\n{ nope }\n${F}`, 'text {"verdict":"approve",} end'];

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const rows = [];
const outcome = (call) => {
  try {
    return { value: JSON.stringify(call()) };
  } catch (error) {
    return { name: error.name, message: error.message };
  }
};
for (const input of texts) rows.push({ kind: "text", input, ...outcome(() => JSON.parse(input)), node });
for (const input of sdkInputs) {
  const got = await safeParseJSON({ text: input });
  const told = got.success
    ? { value: JSON.stringify(got.value) }
    : { name: got.error.name, message: got.error.message, cause: { name: got.error.cause.name, message: got.error.cause.message } };
  rows.push({ kind: "sdk", input, ...told, sdk, node });
}
for (const input of plannerInputs) rows.push({ kind: "planner", input, ...outcome(() => parsePlannerJson(input)), node });
for (const input of resultInputs) {
  rows.push({ kind: "critic", input, ...outcome(() => critic.parseCriticResult(input)), node });
  rows.push({ kind: "planner-result", input, ...outcome(() => plannerResult.parseWorkflowPlannerResult(input, "phase")), node });
}
fs.writeFileSync(OUT, rows.map((row) => `${ascii(row)}\n`).join(""));
console.log(`${rows.length} rows under node ${node}, provider-utils ${sdk}`);
