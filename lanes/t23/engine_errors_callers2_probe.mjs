// Lane t23 run 29, step B2d: the KINDS of input that engine_errors_callers_probe.out does not hold, for
// the callers of JSON.parse whose port handed out the wording of the Rust JSON library: safeParseJSON of
// the AI SDK and the workflow parsers. (The third, parseErrorResponse of the MCP client, stands in
// engine_errors_oauth_probe.out.)
// Taken twice: the first take held 23 rows of the wrong package (@modelcontextprotocol/sdk 1.29.0, which
// the original's mcp adapter does not import). The second take left them out. A third take, by run 30,
// changed the form of one row and nothing else: a text with half of a surrogate pair is no JSON that
// every reader takes, so it stands as the list of its UTF-16 units, messageUnits, as in
// engine_errors_probe.out.
// Kinds: empty, white space only, no JSON at all, a cut text, a value of another type than the caller
// wants, a character outside ASCII, several lines, many levels.
// Run: HOME=<scratch home> /usr/bin/node lanes/t23/engine_errors_callers2_probe.mjs
// The wording is that of the node that runs it; every row names it. No network, no file but the record.
import fs from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const OUT = fileURLToPath(new URL("./engine_errors_callers2_probe.out", import.meta.url));
if (fs.existsSync(OUT) && fs.readFileSync(OUT, "utf8").includes('"messageUnits":')) throw new Error("the record exists");
const node = process.version;
if (process.versions.bun) throw new Error("this probe asks node");

const versionOf = (name) => JSON.parse(fs.readFileSync(`${BUILD}/node_modules/${name}/package.json`, "utf8")).version;
const { safeParseJSON } = createRequire(`${BUILD}/package.json`)("@ai-sdk/provider-utils");
const sdk = versionOf("@ai-sdk/provider-utils");
await import("./node_ts_hooks.mjs");
const PARSERS = `${BUILD}/apps/zcode-cli/packages/core/dist/workflow/expert/parsers`;
const { parsePlannerJson } = await import(`${PARSERS}/json.js`);
const critic = await import(`${PARSERS}/critic.js`);
const plannerResult = await import(`${PARSERS}/planner-result.js`);

const c = String.fromCharCode;
const NBSP = c(0xa0);
const LS = c(0x2028);
const E = c(0xe9);
const HAN = c(0x4e2d, 0x6587);
// U+10400, a letter of two units.
const PAIR = c(0xd801, 0xdc00);
const F = "```";
const deep = (levels) => "[".repeat(levels) + "]".repeat(levels);

const sdkInputs = [
  // White space only, of JSON and of JavaScript.
  "\t\r\n ", NBSP, `${NBSP}{}`, `{}${LS}`,
  // Cut inside a string, an escape, a number, a literal, behind a colon.
  '{"a":"b', '{"a":"\\', '{"a":"\\u00', '{"a":-', '{"a":1.', '{"a":1e', '{"a":tr', '{"a":', '{"a":1,', "[1,", "[",
  // Outside ASCII: where the fault is, before it, behind it, a pair at the cut.
  `${E}`, `{"${E}":1,}`, `{"a":"${HAN}" 1}`, `{"a":${HAN}}`, `[${PAIR}]`, `{"a":"${PAIR.repeat(12)}" x}`,
  // Several lines, as a model writes a call.
  '{\n  "path": "a",\n  "text": "b"\n  "more": 1\n}', '{\r\n  "path": "a",\r\n}', `{"command":"cat <<'EOF'\nx\nEOF"}`,
  // No value of JSON, though JavaScript has it.
  "NaN", "Infinity", "{a:1}", "01", "+1", ".5", "// c\n{}", c(0),
  // Values of another type than an object, and many levels (the Rust library refuses 128).
  "[]", "true", "-0", '""', `"${HAN}"`, `"\\u4e2d${E}"`, deep(200),
];
const plannerInputs = [
  "", "  \n ", NBSP, "no graph today", `${HAN}`, `${F}json\n${F}`, `${F}`, "} {", "}{", "{}", `${NBSP}{bad${NBSP}`, `${NBSP}{"a":1}${LS}`,
  '{"a":"b', '{"a":1,', `${F}json\n{"a":[1,2\n${F}`, `${F}json\n[1,2\n${F}`,
  `{"${E}" 1}`, `text {"a":"${HAN}",} end`, `${F}\n${HAN}\n${F}`, `${F}json\n["${PAIR}",]\n${F}`,
  '{\n  "nodes": [\n    {"id": "a"}\n    {"id": "b"}\n  ]\n}', '{\r\n"a":1\r\n"b":2}',
  `${F}json\n[1]\n${F}`, `${F}json\n"text"\n${F}`, `${F}json\nnull\n${F}`, `${F}json\n7\n${F}`, `${F}JSON\n{"a":1}\n${F}`, `${F}js\n{"a":1}\n${F}`,
  `{"a":${deep(200)}}`,
];
const resultInputs = [
  "", " ", "no verdict today", '{"verdict":"pass"', `{"${E}" 1}`, `${F}json\n[1]\n${F}`, `${F}json\n"text"\n${F}`, `${F}json\nnull\n${F}`, `${F}json\n7\n${F}`,
];

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const rows = [];
const outcome = (call) => {
  try {
    return { value: JSON.stringify(call()) };
  } catch (error) {
    return { name: error.name, message: error.message };
  }
};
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
const units = (text) => Array.from({ length: text.length }, (_, at) => text.charCodeAt(at));
const whole = (value) =>
  value !== null && typeof value === "object"
    ? Object.fromEntries(Object.entries(value).map(([key, member]) => (typeof member === "string" && !member.isWellFormed() ? [`${key}Units`, units(member)] : [key, whole(member)])))
    : value;
fs.writeFileSync(OUT, rows.map((row) => `${ascii(whole(row))}\n`).join(""));
console.log(`${rows.length} rows under node ${node}, provider-utils ${sdk}`);
