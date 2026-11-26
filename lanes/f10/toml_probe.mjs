// Emits Rust test vectors for crates/zc-libs/src/toml.rs from the real smol-toml 1.6.1.
import { parse, stringify } from "smol-toml";

const canon = (v) => v === null ? "null" : Array.isArray(v) ? "[" + v.map(canon).join(",") + "]"
  : typeof v === "bigint" ? v.toString()
  : typeof v === "object" ? "{" + Object.keys(v).sort().map((k) => JSON.stringify(k) + ":" + canon(v[k])).join(",") + "}"
  : typeof v === "number" ? (Number.isFinite(v) ? String(Object.is(v, -0) ? 0 : v) : "null")
  : JSON.stringify(v);

const valid = [
  "", "a = 1", "a = 1\nb = 2.5\nc = true\nd = \"s\"", "a = 0x1F\nb = 0o17\nc = 0b101\nd = 1_000\ne = +5\nf = -7",
  "a = 1e3\nb = 6.02e23\nc = -0.0\nd = inf\ne = -inf\nf = nan\ng = 5e-1\nh = 1_0.5",
  "s = 'lit\\eral'\nt = \"esc\\t\\n\\\"\\\\\\u00e9\\U0001F600\"", "m = \"\"\"\nfirst\nsecond \\\n   third\"\"\"\nl = '''\nraw\n  text'''",
  "[t]\na = 1\n[t.u]\nb = 2\n[v]\nc = 3", "[[arr]]\nx = 1\n[[arr]]\nx = 2\n[arr.sub]\ny = 3", "a.b.c = 1\na.b.d = 2\n[x]\ny.z = 3",
  "arr = [1, 2,\n 3, # c\n]\nmixed = [1, \"a\", [true]]\nempty = []", "inl = { a = 1, b = { c = [1, 2] }, \"d e\" = 'x' }",
  "# comment\na = 1 # trailing\n\n\n[t] # header comment\nb = 2", "\"quoted key\" = 1\n'lit key' = 2\n3 = 4\nsub.\"k.k\" = 5", "a = 1\r\nb = 2\r\n",
  "[a.b.c]\nx = 1\n[a]\ny = 2", "[mcp_servers.fs]\ncommand = \"npx\"\nargs = [\"-y\", \"server\"]\n[mcp_servers.fs.env]\nKEY = \"v\"",
  "[ a . b ]\nc = 1", "a = \"\"\"\"quoted\"\"\"\"", "a = 9007199254740991", "a = \"tab\tok\"", "a = [ [1, 2], [\"x\"] ]", "[[a]]\n[[a]]\nb = 1", "a = { }",
  "x = [\n  { n = 1 },\n  { n = 2 },\n]", "model = \"gpt\"\n\n[model_providers.p]\nname = \"P\"\nbase_url = \"http://x\"",
];
console.log("// (document, OK canonical value)");
for (const doc of valid) console.log(`    (${JSON.stringify(doc)}, ${JSON.stringify(canon(parse(doc)))}),`);

const invalid = [
  "a = ", "a = 1\na = 2", "[t]\n[t]", "a = 1 b = 2", "a = [1, 2", "a = \"unterminated", "a = 'x\nb = 1", "[a]\nb = 1\n[a.b]", "a.b = 1\n[a]",
  "a = { x = 1 }\na.y = 2", "a = [1]\n[[a]]", "= 1", "a = 01", "a = 1__0", "a = _1", "a = 1.", "a = .5", "a = 0x", "a = +0x1", "a = \"\\q\"", "a = '''x",
  "[a", "[[a]", "a = 1,", "a = {x = 1,}", "a = {x = 1\n}", "key", "a = tru", "a = \"\u0001\"", "[a]\n[a.b]\n[a]", "a = 1\n[a]", "[a]\nb = 1\n[a]\nc = 2",
  "a = 9223372036854775807", "a = -9007199254740992", "a = 'x' 'y'", "a = \"\"\"x\"\"\"\"\"\"", "[a.b]\n[a]\n[a.b]", "a.b = 1\na = 2", "a = nan1", "a = 1e", "a = 0b2", "a = 0o8",
];
console.log("// invalid documents");
for (const doc of invalid) {
  let r; try { parse(doc); r = "valid"; } catch { r = "invalid"; }
  console.log(`    (${JSON.stringify(doc)}, ${r === "valid"}),`);
}

const values = [
  { a: 1, b: "s", c: true, d: [1, 2], e: { f: 1, g: { h: 2 } }, arr: [{ x: 1 }, { x: 2 }], "k k": 1, empty: {}, emptyArr: [], f: 1.5, neg: -3 },
  { model: "x", mcp_servers: { fs: { command: "npx", args: ["-y", "s"], env: { K: "v" } } } },
  { nested: { arr: [{ a: 1, sub: { b: 2 } }] } },
  { s: "quote\" back\\ nl\n tab\t del\x7f ctrl\u0001 é\u{1F600}" },
  { a: null, b: 1 },
  { top: 1, t: { inner: [1, [2, 3], "x"] }, u: {} },
  { "a.b": { "c d": 1 } },
  { f: 0.1, big: 1e21, small: 1e-7, nan: NaN, inf: Infinity },
];
console.log("// stringify examples");
for (const v of values) console.log(`    (${JSON.stringify(v)}, ${JSON.stringify(stringify(v))}),`);
