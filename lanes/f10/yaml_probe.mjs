// Observes yaml 2.9.0 parse(): values for valid inputs, codes, messages and positions for errors.
import { parse, parseDocument } from "yaml";

const inputs = [
  // scalars and typing
  "", "# only a comment", "---", "--- \n...", "a", "42", "0x1F", "0o17", "017", "+12", "-0", "1_000", "1.5", "1.", ".5", "1e3", "1E+3", "-.inf", ".NaN", "~", "null", "Null", "NULL", "nUll", "true", "True", "TRUE", "tRue", "yes", "no", "on", "off", "0b101", "1:30", "2001-12-14", "12345678901234567890", "123456789012345678901234567890",
  // maps and seqs
  "a: 1\nb: 2", "a:\n  b: 1\n  c:\n    - x\n    - y\nd: z", "- a\n- b\n-\n- c", "- - a\n  - b\n- - c", "- a: 1\n  b: 2\n- c: 3", "a:\n- x\n- y\nb: 1", "a: [1, 2, 3]\nb: {x: 1, y: [a, b]}", "[a, b,\n c]", "{a: 1,\n b: 2}", "{a, b: , c: 3}", "[a: 1, b]", "[? a : b]", "{? a}", "? a\n: b", "? - x\n  - y\n: z", "? a\n? b", "a: &x 1\nb: *x", "- &a [1]\n- *a", "a: !!str 5\nb: !!int '7'\nc: !!float 3\nd: !!null x", "!custom foo", "a: !foo bar", "<<: {a: 1}\nb: 2",
  // quoted
  "'it''s'", "\"a\\tb\\u00e9\\x41\\n\"", "\"a\n  b\n\n  c\"", "'a\n  b\n\n  c'", "key: \"multi\n  line\"", "\"\\q\"", "'unterminated", "\"unterminated", "a: 'b' c", "a: \"b\" c", "\"a\": 1\n'b': 2",
  // plain multi-line
  "a: b\n  c\n  d", "a: b\n\n  c", "- a\n  b", "a b c: d e", "a:b", "a: b:c", "url: http://x.y/z?q=1#frag", "a: b #c", "a: b#c", "a: #c\n  b: 1", "k: v # c1\n# c2\nk2: v2",
  // block scalars
  "a: |\n  x\n  y\nb: 1", "a: |-\n  x\n\n\nb: 1", "a: |+\n  x\n\n\nb: 1", "a: >\n  x\n  y\n\n  z\nb: 1", "a: >-\n  x\n   more\n  y", "a: |2\n   x\n  y", "a: |\n\n  x", "a: |\nb: 1", "a: |1\n x", "- |\n  x\n- >\n  y", "|\n  a\n  b", "a: |\n x\n  y\n   z", "a: |\n  x\n y",
  // comments and structure
  "# c\na: 1 # d\n# e\nb: 2\n", "a:\n  # c\n  b: 1", "a: 1\n\n\nb: 2", "a:\n\n  - 1\n\n  - 2", "- a\n# c\n- b",
  // errors
  "a: b: c", "a: b\n c: d", "a:\n  b\n  c: d", "a: 1\n  b: 2", "a: 1\nb", "a: 1\n- b", "- a\nb: 1", "a: [1, 2", "a: {x: 1", "a: ]", "a: }", "[a, b]]", "a:\tb", "\ta: 1", "a: 1\n\tb: 2", "a:\n\t- x", "a: 1\na: 2", "{a: 1, a: 2}", "- a\n - b", "a: @x", "a: `x", "@a", "%a", "a: |\n  x\n y: 1", "key: [a, b\nother: c", "a: 'x\ny: 2", "&a", "*a", "a: *missing", "a: &x 1\n b: 2", "? a\n b", "- : x", ": x", "a: - b", "- - ", "'a': 'b'\n'c'", "a:\n  - b\n c: d", "a: [\n]", "a: {\n}", "k: v\n---\nk2: v2", "---\na: 1\n---\nb: 2", "a: 1\n...\nb: 2",
  "name: x\ndescription: Use when: a thing", "description: Fix: the bug\nname: y", "tools: Read, Grep\nallowed-tools: [Read, Grep]",
  "a: \"x\" # c\nb: 'y'", "title: Hello, World!\nflag: yes\nversion: 1.0\nn: 010\nlist: [a, b]\nempty:\nnull_v: null\ntilde: ~\n",
  "a: 'x''y'\nb: \"x\\\"y\"", "list:\n- name: a\n  value: 1\n- name: b\n  value: 2", "x: !!binary aGVsbG8=", "x: !!set {a, b}", "x: !!omap [a: 1]", "x: !!timestamp 2001-12-14", "1: a\ntrue: b\nnull: c\n~: d\n1.5: e\n[1]: f\n",
  "\uFEFFa: 1", "a: 1\r\nb: 2\r\n", "a: |\r\n  x\r\n  y\r\n", "a: \u00e9\u65e5\u672c", "a: \"\\U0001F600\"", "a: \"\\ud83d\\ude00\"",
];

function describe(e) {
  const err = e.errors?.[0] ?? e;
  return { name: e.name, code: err.code, msg: String(e.message).split("\n")[0], pos: err.pos, linePos: err.linePos };
}

process.removeAllListeners("warning");
process.on("warning", () => {});
for (const src of inputs) {
  let out;
  try {
    const value = parse(src);
    let doc;
    try { doc = parseDocument(src); } catch { doc = null; }
    out = "OK " + JSON.stringify(value) + (doc && doc.warnings.length ? "  WARN " + doc.warnings.map((w) => w.code + ":" + w.message.split("\n")[0]).join("|") : "");
    if (Object.is(value, -0)) out += " (negzero)";
  } catch (e) {
    out = "ERR " + JSON.stringify(describe(e));
  }
  console.log(JSON.stringify(src) + "\n   " + out);
}
