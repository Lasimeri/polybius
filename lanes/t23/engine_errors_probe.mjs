// Lane t23 run 27, step B1: how NODE words the errors of its engine for the inputs whose text the
// older records hold in bun's wording. One JSON object per line, `node` = the version that answered:
//   kind "record": { record, line, class, call, input, bun, text, original?, node }
//     record, line: where the older record holds bun's text (the probe looks it up there and stops
//             when it is not found). call: the file and line of the original that makes the error.
//     text:   node's text for the same input, asked of the engine directly.
//     original: the same error as the ORIGINAL's compiled function hands it out under node, where one
//             can be called without a program around it.
//   kind "port": { file, line, class, input, text, node }: a Rust file that holds bun's text and whose
//     record is not among the older ones.
//   kind "table": { input, text | value, node }: what JSON.parse answers, a value as the text
//     JSON.stringify makes of it: the inputs of the table in
//     crates/zc-adapters/src/config/file_config_adapter.rs, then the edges of node's own rules (the
//     source text it quotes, line and column).
//   kind "deep": { depth, closed, text | parsed, node }: nested lists.
// class: "json" (a text that does not parse), "property" (a property of undefined or null).
// Inputs and texts are ASCII: a UTF-16 unit above U+007E is written as an escape. An input or a text
// with half of a surrogate pair stands as the list of its units, inputUnits or textUnits.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/engine_errors_probe.mjs
// `./x js lanes/t23/engine_errors_probe.mjs check` asks bun for the same inputs, compares with the
// older records and writes nothing.
import fs from "node:fs";
import { dirname, join } from "node:path";
const HERE = import.meta.dirname;
const CHECK = process.argv[2] === "check";
const node = process.versions.bun ? `bun ${process.versions.bun}` : process.version;
const parse = (input) => { try { return { value: JSON.stringify(JSON.parse(input)) }; } catch (error) { return { text: error.message }; } };
const failure = (action) => { try { action(); } catch (error) { return error.message; } throw new Error("nothing was thrown"); };
const property = {
  // Parameters, as bun writes a constant of one use into the expression it names.
  "manifest.mcpServers": () => failure(() => ((manifest) => manifest.mcpServers)(JSON.parse("null"))),
  "owner.pid": () => failure(() => ((owner) => owner.pid)(JSON.parse("null"))),
  "broker.listPendingRequests": () => failure(() => ((broker) => broker.listPendingRequests)(undefined)),
};

const LOADER = "adapters/src/plugins/index.ts:952";
const MARKET = "adapters/src/plugins/marketplace.ts";
const RUNTIME = "bootstrap/src/app/official-plugin-runtime.ts:56";
const EXPECTED = "JSON Parse error: Expected '}'";
const EOF = "JSON Parse error: Unexpected EOF";
const MARK = "\ufeff";
const NULL_MANIFEST = "null is not an object (evaluating 'manifest.mcpServers')";
// record, line, call, input, bun's text
const older = [
  ...[22, 23, 24, 28, 29, 34].map((line) => ["lanes/t23/plugins_program_probe.out", line, LOADER, "{ no json", EXPECTED]),
  ["lanes/t23/marketplace_steps_probe.out", 3, `${MARKET}:1245`, "{", EXPECTED],
  ["lanes/t23/marketplace_steps_probe.out", 4, `${MARKET}:1738`, "nope", 'JSON Parse error: Unexpected identifier "nope"'],
  ["lanes/t23/marketplace_steps_probe.out", 9, `${MARKET}:2408`, '{"name":', EOF],
  ["lanes/t23/marketplace_steps_probe.out", 13, `${MARKET}:690`, "<html>", "JSON Parse error: Unrecognized token '<'"],
  ["lanes/t23/plugin_seed_leaves_probe.out", 58, "bootstrap/src/app/official-plugin-seed-lock.ts:92", "null", "null is not an object (evaluating 'owner.pid')", "owner.pid"],
  ["lanes/t23/plugin_seed_leaves_probe.out", 66, RUNTIME, "null", NULL_MANIFEST, "manifest.mcpServers"],
  ["lanes/t23/plugin_seed_leaves_probe.out", 67, RUNTIME, "{ nope", EXPECTED],
  ["lanes/t23/plugins_changes_probe.out", 6, MARKET, "{ nope", EXPECTED],
  ["lanes/t23/plugins_changes_probe.out", 23, MARKET, "{ nope", EXPECTED],
  ["lanes/t23/plugins_changes_probe.out", 30, MARKET, "{ nope", EXPECTED],
  ["lanes/t23/bundled_plugins_probe.out", 20, RUNTIME, "{ nope", EXPECTED],
  ["lanes/t23/bundled_plugins_probe.out", 21, RUNTIME, "null", NULL_MANIFEST, "manifest.mcpServers"],
  ["lanes/t23/bundled_plugins_probe.out", 24, RUNTIME, `${MARK}{"name":"android-emulator"}`, `JSON Parse error: Unrecognized token '${MARK}'`],
  ["lanes/t23/plugin_parts_probe.out", 4, "adapters/src/plugins/hook-sources.ts:155", "{ nope", EXPECTED],
  ["lanes/t23/plugin_parts_probe.out", 20, "adapters/src/plugins/mcp.ts:108", "{", EXPECTED],
  ["lanes/t23/plugin_loader_probe.out", 6, LOADER, "{ nope", EXPECTED],
  ["lanes/t23/plugin_loader_probe.out", 6, LOADER, "", EOF],
  ["lanes/t23/plugin_loader_probe.out", 6, LOADER, `${MARK}{}`, `JSON Parse error: Unrecognized token '${MARK}'`],
  ["lanes/t19/parsers_probe.out", 7, "core/src/workflow/expert/parsers/json.ts:13", "{ nope }", EXPECTED],
  ["lanes/t19/parsers_probe.out", 10, "core/src/workflow/expert/parsers/json.ts:4", "{bad", EXPECTED],
  ["lanes/t22/sdk_auth_probe.out", 23, "the MCP SDK, parseErrorResponse", "<html>bad</html>", "JSON Parse error: Unrecognized token '<'"],
];
const port = [
  ["crates/zc-core/src/runtime/methods/config.rs", 395, "undefined", "broker.listPendingRequests"],
  ["crates/zc-bootstrap/src/app/legacy_cli_personal_provider_config_importer.rs", 690, '{"provider": '],
  ["crates/zc-bootstrap/src/app/legacy_cli_personal_provider_config_importer.rs", 691, ""],
  ["crates/zc-adapters/src/config/config_factory.rs", 1961, '{ "permission": { "mode": "plan" }, }\n'],
  ["crates/zc-adapters/src/config/config_factory.rs", 1964, '// comment\n{ "permission": { "mode": "plan" } }\n'],
  ["crates/zc-adapters/src/config/config_factory.rs", 1967, ""],
  ["crates/zc-adapters/src/config/config_factory.rs", 1970, `${MARK}{ "permission": { "mode": "plan" } }\n`],
  ["crates/zc-adapters/src/model/model_option_map_fetch.rs", 256, "{"],
  ["crates/zc-adapters/src/model/model_option_map_fetch.rs", 257, ""],
  ["crates/zc-adapters/src/model/model_option_map_fetch.rs", 258, '{"a":'],
  ["crates/zc-adapters/src/model/model_option_map_fetch.rs", 259, "[1"],
  ["crates/polybius/src/chat_config.rs", 1600, '{ "revision": 1, }'],
  ["crates/polybius/src/chat_config.rs", 1932, '{ "permission": { "mode": "plan" }, }\n'],
  ["crates/polybius/src/chat_config.rs", 2022, '{"schemaVersion": 1, '],
  ["crates/polybius/src/chat_config.rs", 3315, '{ "schemaVersion": 1, }'],
  ["crates/polybius/src/chat_config.rs", 3327, '{ "model": "local/m1", }'],
  ["crates/polybius/tests/agent_loop.rs", 9589, '{ "permission": { "mode": "plan" }, }'],
  ["crates/polybius/tests/agent_loop.rs", 10537, "{bad json\n"],
  ["crates/zc-aisdk/tests/openai_responses.rs", 701, "{not json}"],
  ["crates/zc-aisdk/tests/anthropic.rs", 772, "{not json}"],
  ["crates/zc-aisdk/tests/anthropic.rs", 846, '{"content": ['],
  ["crates/zc-aisdk/tests/stream_text.rs", 842, "{not json}"],
  ["crates/zc-aisdk/tests/stream_text.rs", 952, "{bad"],
  ["crates/zc-aisdk/tests/stream_text.rs", 996, '{"choices": ['],
  ["crates/zc-aisdk/tests/stream_text.rs", 1021, "not json"],
];

const u = (hex) => `\\u${hex}`;
const table = [
  // The table of file_config_adapter.rs, in its order.
  "", " ", "\n", "{", "[", "{ bad", '{ "a" }', '{ "a": }', '{ "a": 1,}', '{ "a": 1 "b": 2}', "[1,]", "[1 2]", '{"a":1}x', '{"a":1} // c', "// c", "/* c */ {}",
  `${MARK}{}`, "'a'", "{'a':1}", "{a:1}", "tru", "truex", "nul", "NaN", "Infinity", "-", "-a", "01", "1.", ".5", "1e", "1e+", "+1", '"abc', '"a\\x"', '"a\\u12"', '"a\nb"',
  '"\t"', "]", "}", ":", ",", '{"a" 1}', "{,}", "[,1]", '{"a":1,,}', "1 2", "{} {}", "\0", "x", "@", "\u00e9", '{"a":\u00a01}', '{"a":1', "[1", '{"a"', '{"a":', '"',
  '["a" "b"]', '{"a":[}', '{"a":{]}', "-01", "1e5x", "0x10", "[true false]", '{"a":true,}', '{"a":tru}', "\u2028", "[1,\n2,\n]", '{\n  "a": 1,\n}\n', "falsy", "nulll",
  '["\\u00G0"]', '"\\', "[1]]", "{}}", "\r\n{", "\v{}", "\f{}", "(", ")", "=", ";", "$a", "_a", "a1", "[1e]", "[1.e5]", "[-]", "1.5e", "[01]", '{"a"=1}', "[1;]",
  '{"a":1;}', "[(]", '{"a":)}', "[1E+5,2e-3,-0.0e-0]", "1.5e+", "[1e5.5]", "[.]", "{.}", '{"a":.5}', "-.5", "[--1]", "[1-]", `["${u("0041")}${u("004a")}"]`,
  `["${u("d801")}${u("dc00")}"]`, '["\\b\\f\\n\\r\\t\\/\\\\\\""]', '["\\\'"]', '["\\a"]', '"\\u', '"\\u00', '"\\u00e', `"${u("00e9")}`, `"${u("00e9")}"`, `["${u("00e9")}`,
  "n", "t", "f", "true", "false", "null", "[true,false,null]", '{"":1}', '"\x7f"', '{"a":1}\n', "[1]\t", '{"a":{"b":{"c":[1,{"d":2,}]}}}', "[1,{]", '[1,{"a"]',
  '{"a":1,"b":2,"a":3}', '{"b":1,"2":2,"1":3,"x":4}', "[1.0,1e2,-0,12345678901234567890,0.1,1E-7,1e21]", '{"__proto__":{"a":1}}', " \t\r\n{ } ",
  // The other tests of that file: a pair of surrogates, a lone one, a number beyond the range.
  "\ud801\udc00", '["a",\ud801\udc00]', `["${u("d800")}"]`, "[1e400]",
  // Texts that node calls by their own name, and the same with a neighbour.
  "undefined", "[object Object]", " undefined", "undefined ", "[object Objec]", "NaN ", "-Infinity", "[undefined]", "object",
  // A string or a number where none may stand, and other tokens after a whole value.
  '{"a":1 2}', '{"a":1 "b"}', '{1:2}', '{"a""b"}', '"a" "b"', '1 "a"', "true false", "[1 null]", "[1 {}]", "null}", '{"a":1]', "[1}", '{"a":1,"b"', '{"a":1,', '{"a":1,1}', "[1,", "[,", "{ ", "[1,,2]",
  // Control characters and escapes at the end of the text.
  '"\x01"', '"a\u2028b"', '"\\u12', '"\\u12G4"', '"abc\\', '["abc', "-1.", "1.5.5", "1.x", "2e", "2ex", "-x", "00", "-00", "0", "- 1", "0.", "[0.]", "[2e+]",
  // How much of the source node quotes: texts of 18 to 24 units with the first bad unit at each edge.
  ...[18, 19, 20, 21, 22, 23, 24].flatMap((length) => [0, 1, 9, 10, 11, length - 11, length - 10, length - 9, length - 1].filter((at, i, all) => at >= 0 && all.indexOf(at) === i)
    .map((at) => `${" ".repeat(at)}#${"abcdefghijklmnopqrstuvwxyz".slice(0, length - at - 1)}`)),
  // The same in a longer text whose other units are seen, with line breaks and pairs in the quote.
  `[${"1,".repeat(20)}x,${"2,".repeat(20)}3]`, `{"key":"value","other":nope,"third":[1,2,3]}`, `{"a":"b\\n",\n"c":\n<x>,\r\n"d":1}\n`, `["\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9",*,"\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9"]`,
  `["\ud801\udc00\ud801\udc00\ud801\udc00\ud801\udc00x",*"\ud801\udc00\ud801\udc00\ud801\udc00\ud801\udc00"]`, `["\ud801\udc00\ud801\udc00\ud801\udc00\ud801\udc00",*x"\ud801\udc00\ud801\udc00\ud801\udc00\ud801\udc00"]`,
  `<html>${"x".repeat(40)}</html>`, `${" ".repeat(30)}\ud801\udc00`, `{"a":1}${" ".repeat(30)}trailing`, "This is a text of a server, not a JSON text.",
  // Line and column.
  "{\n\n  nope", "{\r\n  nope", "{\r  nope", "{\u2028  nope", '{"a":1,\n"b":2,\n}', '[1,\r\n2\r\n3]', '{\n\t"a" 1}', '"a\n', '"a\n"', '[\n"\n"]', '{"\u00e9\ud801\udc00" 1}', '{"\u00e9":1,\n\ud801', "\n\n[1,\n 01]", "\n-", "[\n1.\n]", '"\\u\n1"',
];

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (CHECK) {
  let wrong = 0;
  for (const [record, line, , input, bun, access] of older) {
    const got = access ? property[access]() : parse(input).text;
    if (got !== bun && wrong++ < 5) console.log(`${record}:${line} ${ascii(got ?? null)}`);
  }
  console.log(`${older.length} texts of the older records asked of ${node}: ${wrong} differ`);
  process.exit(wrong === 0 ? 0 : 1);
}

const RUN = 3;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/engine-errors-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const put = (path, text) => { fs.mkdirSync(dirname(path), { recursive: true }); fs.writeFileSync(path, text); };

await import("./node_ts_hooks.mjs");
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createNodePluginAdapter } = await import(`${PACKAGES}/adapters/dist/plugins/index.js`);
const { listPluginHookSources } = await import(`${PACKAGES}/adapters/dist/plugins/hook-sources.js`);
const { loadPluginMcpServerDefinitions } = await import(`${PACKAGES}/adapters/dist/plugins/mcp.js`);
const { writeOfficialPluginRuntimeManifest } = await import(`${PACKAGES}/bootstrap/dist/app/official-plugin-runtime.js`);
const { withOfficialPluginSeedLock } = await import(`${PACKAGES}/bootstrap/dist/app/official-plugin-seed-lock.js`);
const { parsePlannerJson } = await import(`${PACKAGES}/core/dist/workflow/expert/parsers/json.js`);
let places = 0;
const place = () => join(SCRATCH, String(places++));
const told = (diagnostics) => diagnostics.find((it) => /_invalid$|_failed$/.test(it.code))?.message;
const loaded = (root) => ({ id: "demo@market", manifest: { name: "demo" }, manifestPath: join(root, "plugin.json"), marketplace: "market", rootPath: root, source: "cache" });
const originals = {
  [LOADER]: (input) => {
    const root = place();
    put(join(root, "p/.zcode-plugin/plugin.json"), input);
    const config = { dirs: [join(root, "p")], enabled: true, enabledPlugins: {}, extraKnownMarketplaces: {}, options: {}, suppressedBuiltins: [] };
    const request = { config, storageRoot: join(root, "store"), workingDirectory: root };
    return told(createNodePluginAdapter({ storageRoot: join(root, "store") }).discoverPluginsSync(request).diagnostics);
  },
  "adapters/src/plugins/hook-sources.ts:155": (input) => {
    const root = place();
    put(join(root, "hooks/hooks.json"), input);
    const diagnostics = [];
    listPluginHookSources({ diagnostics, loaded: loaded(root) });
    return told(diagnostics);
  },
  "adapters/src/plugins/mcp.ts:108": (input) => {
    const root = place();
    put(join(root, ".mcp.json"), input);
    const diagnostics = [];
    loadPluginMcpServerDefinitions({ diagnostics, loaded: loaded(root) });
    return told(diagnostics);
  },
  [RUNTIME]: (input) => {
    const root = place();
    put(join(root, ".zcode-plugin/plugin.json"), input);
    return failure(() => writeOfficialPluginRuntimeManifest({ pluginName: "demo", rootPath: root, sourceManifestContents: input }));
  },
  "bootstrap/src/app/official-plugin-seed-lock.ts:92": (input) => {
    const target = join(place(), "1.0.0");
    put(`${target}.seed-lock/owner.json`, input);
    return failure(() => withOfficialPluginSeedLock(target, () => 0, { retryDelayMs: 5, timeoutMs: 60 }));
  },
  "core/src/workflow/expert/parsers/json.ts:13": () => failure(() => parsePlannerJson("x { nope } y")),
  "core/src/workflow/expert/parsers/json.ts:4": (input) => failure(() => parsePlannerJson(input)),
};

const LOG = [];
// A text with half of a surrogate pair is no JSON that every reader takes: it is told by its units.
const whole = ([key, value]) => (typeof value === "string" && !value.isWellFormed() ? [`${key}Units`, Array.from({ length: value.length }, (_, at) => value.charCodeAt(at))] : [key, value]);
const say = (row) => LOG.push(ascii({ ...Object.fromEntries(Object.entries(row).map(whole)), node }));
for (const [record, line, call, input, bun, access] of older) {
  const held = fs.readFileSync(join(HERE, "../..", record), "utf8").split("\n")[line - 1];
  const forms = [bun, JSON.stringify(bun).slice(1, -1), ascii(bun).slice(1, -1), JSON.stringify(JSON.stringify(bun).slice(1, -1)).slice(1, -1)];
  if (!forms.some((form) => held.includes(form))) throw new Error(`${record}:${line} does not hold ${ascii(bun)}`);
  const text = access ? property[access]() : parse(input).text;
  const original = originals[call]?.(input);
  if (originals[call] && original === undefined) throw new Error(`${call} told nothing of ${ascii(input)}`);
  say({ kind: "record", record, line, class: access ? "property" : "json", call, input, bun, text, ...(original === undefined ? {} : { original }) });
}
for (const [file, line, input, access] of port) say({ kind: "port", file, line, class: access ? "property" : "json", input, text: access ? property[access]() : parse(input).text });
for (const input of table) say({ kind: "table", input, ...parse(input) });
for (const [depth, closed] of [[1000, true], [1001, true], [5000, true], [200000, false]]) {
  const answer = parse("[".repeat(depth) + (closed ? "]".repeat(depth) : ""));
  say({ kind: "deep", depth, closed, ...("text" in answer ? answer : { parsed: true }) });
}
const all = LOG.join("\n");
if (/[^\x20-\x7e\n]/.test(all) || /\/(media|home|usr)\//.test(all)) throw new Error("a fact of the machine or a character that is not ASCII");
fs.writeFileSync(join(HERE, "engine_errors_probe.out"), `${all}\n`);
console.log(`${LOG.length} rows`);
process.exit(0);
