// Lane t4, part 2: pins what the Rust port of the configuration adapters must reproduce beyond
// config_probe.ts: (A) the JSON.parse error texts of this engine (bun/JSC) for malformed files,
// (B) JSON.parse key order and number forms, (C) parseEnvConfig number spellings (JS Number()),
// (D) loadFileConfig of the ORIGINAL on files with edge values (numbers, nested paths, MCP
// server shapes, plugins, skills): the config patch and the diagnostics.
// Every file lives under lanes/t4/scratch/jsonp/<stamp>; HOME is a scratch directory (guard.ts).
// Printout: lanes/t4/scratch/jsonp-out/<stamp>.txt; stdout: the counts and the printout path.
// Run: env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js lanes/t4/json_parse_probe.ts
import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
import { PK, scratch } from "./guard.ts";

const A = `${PK}/bootstrap/node_modules/@zcode/adapters/src/config`;
const { loadFileConfig } = await import(`${A}/file-config.adapter.ts`);
const { parseEnvConfig } = await import(`${A}/env-config.adapter.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}/jsonp/${stamp}`;
const outDir = `${scratch}/jsonp-out`;
mkdirSync(outDir, { recursive: true });
mkdirSync(root, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
let lines = 0;
// Non-ASCII characters are printed as \u{XXXX} so the printout stays ASCII.
const ascii = (s: string) =>
  [...s].map((c) => (c.codePointAt(0)! > 0x7e ? `\\u{${c.codePointAt(0)!.toString(16)}}` : c)).join("");
const out = (label: string, value: string) => {
  lines += 1;
  appendFileSync(outFile, `${label}\t${ascii(value.split(root).join("<ROOT>"))}\n`);
};

// (A) JSON.parse error texts. Each input is given as a JS string; the label is its index.
const bad: string[] = [
  "", " ", "\n", "{", "[", "{ bad", "{ \"a\" }", "{ \"a\": }", "{ \"a\": 1,}", "{ \"a\": 1 \"b\": 2}",
  "[1,]", "[1 2]", "{\"a\":1}x", "{\"a\":1} // c", "// c", "/* c */ {}", "\ufeff{}", "'a'",
  "{'a':1}", "{a:1}", "tru", "truex", "nul", "NaN", "Infinity", "-", "-a", "01", "1.", ".5", "1e",
  "1e+", "+1", "\"abc", "\"a\\x\"", "\"a\\u12\"", "\"a\nb\"", "\"\t\"", "]", "}", ":", ",",
  "{\"a\" 1}", "{,}", "[,1]", "{\"a\":1,,}", "1 2", "{} {}", "\u0000", "x", "@", "\u00e9",
  "{\"a\":\u00a01}", "{\"a\":1", "[1", "{\"a\"", "{\"a\":", "\"", "[\"a\" \"b\"]", "{\"a\":[}",
  "{\"a\":{]}", "-01", "1e5x", "0x10", "[true false]", "{\"a\":true,}", "{\"a\":tru}", "\u2028",
  "[1,\n2,\n]", "{\n  \"a\": 1,\n}\n", "falsy", "nulll", "[\"\\u00G0\"]", "\"\\", "[1]]", "{}}",
  "\r\n{", "\u000b{}", "\u000c{}",
];
bad.forEach((text, index) => {
  try {
    const v = JSON.parse(text);
    out(`A${index}`, `OK ${JSON.stringify(v)}`);
  } catch (error) {
    out(`A${index}`, `${(error as Error).name}: ${(error as Error).message}`);
  }
});

// (B) valid texts: key order, duplicate keys, number forms.
const good: string[] = [
  "{\"a\":1,\"b\":2,\"a\":3}", "{\"b\":1,\"2\":2,\"1\":3,\"x\":4}", "[1.0,1e2,-0,12345678901234567890,0.1,1E-7,1e21,1e400,-1e400]",
  "{\"__proto__\":{\"a\":1}}", "\"\\u00e9\\ud83d\\ude00\\/\"", " \t\r\n{ } ", "[\"\\ud800\"]",
];
good.forEach((text, index) => {
  try {
    const v = JSON.parse(text);
    out(`B${index}`, `${JSON.stringify(v)} keys=${typeof v === "object" && v ? JSON.stringify(Object.keys(v)) : "-"}`);
  } catch (error) {
    out(`B${index}`, `THROWS ${(error as Error).message}`);
  }
});

// (C) parseEnvConfig number spellings.
const spellings = ["1e3", "0x10", " 7 ", "Infinity", "-Infinity", "1.5", "+5", "0b11", "1_000", "08", "-0", "\t9\n", "0o7", "1e400", ".5", "5.", "abc"];
spellings.forEach((s, index) => {
  out(`C${index}`, `${JSON.stringify(s)} -> ${JSON.stringify(parseEnvConfig({ ZCODE_HTTP_TIMEOUT: s }))} raw=${String(parseEnvConfig({ ZCODE_HTTP_TIMEOUT: s }).network?.timeout)}`);
});
out("C.order", JSON.stringify(parseEnvConfig({ ZCODE_TIMEOUT: "1", ZCODE_LOG_FORMAT: "Json", ZCODE_HTTP_TIMEOUT: "2", ZCODE_SESSION_DB: "/a", ZCODE_STORAGE_DIR: "/s" })));
out("C.prefix", JSON.stringify(parseEnvConfig({ zcode_HTTP_TIMEOUT: "5", ZCODE_: "x", ZCODE_STORAGE_DIR_X: "y" })));

// (D) loadFileConfig on edge files (raw text written as given).
const files: Array<[string, string]> = [
  ["num-overflow", "{\"network\":{\"timeout\":1e400}}"],
  ["num-fraction", "{\"network\":{\"timeout\":1.5},\"toolConcurrency\":{\"maxConcurrency\":0.5}}"],
  ["num-tiny", "{\"toolConcurrency\":{\"maxConcurrency\":1e-7}}"],
  ["num-bigint", "{\"modelAnomalyGuard\":{\"toolCallWarningThreshold\":1e21,\"maxBudgetWarningsPerTurn\":-0}}"],
  ["num-negzero", "{\"network\":{\"timeout\":-0}}"],
  ["two-issues", "{\"permission\":{\"mode\":\"x\",\"allowedTools\":[1]},\"features\":{\"mcp\":1}}"],
  ["hook-missing-command", "{\"hooks\":{\"events\":{\"Stop\":[{\"hooks\":[{\"type\":\"command\"}]}]}}}"],
  ["hook-bad-type", "{\"hooks\":{\"events\":{\"Stop\":[{\"hooks\":[{\"type\":\"x\",\"command\":\"c\"}]}]}}}"],
  ["hook-empty", "{\"hooks\":{\"events\":{\"Stop\":[{\"hooks\":[]}]}}}"],
  ["hook-matcher-extra", "{\"hooks\":{\"events\":{\"Stop\":[{\"hooks\":[{\"type\":\"process\",\"command\":\"c\",\"x\":1}],\"y\":2}]}}}"],
  ["hook-shell", "{\"hooks\":{\"enabled\":true,\"events\":{\"PreToolUse\":[{\"matcher\":\"Bash\",\"hooks\":[{\"type\":\"command\",\"command\":\"c\",\"shell\":true,\"async\":false,\"timeout\":3}]}]}}}"],
  ["hook-shell-false", "{\"hooks\":{\"events\":{\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"c\",\"shell\":false}]}]}}}"],
  ["mcp-shapes", "{\"mcp\":{\"servers\":{\"sse\":{\"type\":\"sse\"},\"oauth\":{\"type\":\"http\",\"url\":\"u\",\"oauth\":{\"type\":\"client_credentials\"}},\"proto\":{\"command\":\"c\",\"protocolVersion\":\"x\"},\"ws\":{\"type\":\"ws\",\"url\":\"u\"},\"str\":\"x\",\"nul\":null,\"blank\":{\"command\":\"  \"},\"empty\":{},\"num\":{\"command\":\"c\",\"timeoutMs\":0},\"envnum\":{\"command\":\"c\",\"env\":{\"A\":1}}}}}"],
  ["mcp-good-shapes", "{\"mcp\":{\"servers\":{\"h\":{\"url\":\"http://127.0.0.1:9\",\"oauth\":{\"type\":\"authorization_code\",\"scope\":\"s\"},\"alwaysLoad\":true,\"protocolVersion\":\"2026-07-28\",\"timeoutMs\":5},\"s\":{\"type\":\"sse\",\"url\":\"http://127.0.0.1:8\",\"headers\":{\"a\":\"b\"},\"enable\":true},\"both\":{\"command\":\"c\",\"env\":{\"E\":\"1\"},\"environment\":{\"X\":\"2\"},\"http_headers\":{\"q\":\"r\"}},\"hh\":{\"type\":\"http\",\"url\":\"u\",\"headers\":{\"k\":\"v\"},\"http_headers\":{\"q\":\"r\"}}}}}"],
  ["mcp-not-object", "{\"mcp\":[]}"],
  ["mcp-servers-null", "{\"mcp\":{\"servers\":null},\"logging\":{\"level\":\"warn\"}}"],
  ["mcp-extra-key", "{\"mcp\":{\"servers\":{},\"other\":1}}"],
  ["plugins-bad", "{\"plugins\":{\"extraKnownMarketplaces\":{\"m\":{\"source\":{\"source\":\"svn\"}}},\"options\":{\"p\":{\"k\":[1]}},\"dirs\":[\"\"]}}"],
  ["plugins-good", "{\"plugins\":{\"extraKnownMarketplaces\":{\"g\":{\"source\":{\"source\":\"github\",\"repo\":\"o/r\",\"sparsePaths\":[\"a\"]}},\"u\":{\"source\":{\"source\":\"url\",\"url\":\"http://127.0.0.1:1/m.json\"}}},\"options\":{\"p\":{\"s\":\"v\",\"n\":2,\"b\":false}},\"suppressedBuiltins\":[\"x@m\",\"x@m\"],\"foo\":1}}"],
  ["skills-catchall", "{\"skills\":{\"x\":{\"enable\":\"no\"}}}"],
  ["skills-catchall-num", "{\"skills\":{\"x\":5}}"],
  ["skills-windows", "{\"skills\":{\"C:\\\\a\\\\SKILL.md\":{\"enable\":false},\"\\\\\\\\srv\\\\SKILL.md\":{},\"/u\":{\"enable\":true,\"more\":1},\"enabled\":true}}"],
  ["skill-passthrough", "{\"skill\":{\"/a\":{\"enable\":true,\"extra\":1}},\"skills\":{\"/a\":{\"enable\":false},\"/b\":{}},\"command\":{\"/c\":{\"x\":1}}}"],
  ["skill-bad", "{\"skill\":{\"/a\":{\"enable\":1}}}"],
  ["ui-null", "{\"ui\":null}"],
  ["schema-num", "{\"$schema\":1}"],
  ["unknown-nested", "{\"permission\":{\"mode\":\"plan\",\"other\":1},\"storage\":{\"x\":1}}"],
  ["legacy-cua-both", "{\"plugins\":{\"enabledPlugins\":{\"computer-use@zcode-plugins-official\":false},\"suppressedBuiltins\":[\"computer-use@zcode-plugins-official\",\"zcode-cua@zcode-plugins-official\"]}}"],
  ["deep-array-index", "{\"permission\":{\"disallowedTools\":[\"a\",2,\"c\",4]}}"],
  ["nul-in-key", "{\"a\\u0000b\":1}"],
];
files.forEach(([name, text]) => {
  const path = `${root}/${name}.json`;
  writeFileSync(path, text);
  const r = loadFileConfig(path);
  out(`D.${name}`, JSON.stringify({ loaded: r.loaded, config: r.config, diagnostics: r.diagnostics.map((d: Record<string, unknown>) => d.message) }));
});
console.log(`A ${bad.length}\tB ${good.length}\tC ${spellings.length}\tD ${files.length}\tlines ${lines}\tprintout\tlanes/t4/scratch/jsonp-out/${stamp}.txt`);
