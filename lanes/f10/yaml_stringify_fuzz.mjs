// Differential generator for crates/zc-libs/src/yaml.rs (stringify side). One line per case:
// index, the canonical input JSON (keys sorted), the output of YAML.stringify as JSON, and the
// output with { lineWidth: 0 }.
//   ./x js lanes/f10/yaml_stringify_fuzz.mjs [cases]
import { stringify } from "yaml";

const CASES = Number(process.argv[2] ?? 300);

function Rng(seed) {
  let x = seed >>> 0;
  return {
    next() { x ^= x << 13; x >>>= 0; x ^= x >>> 17; x ^= x << 5; x >>>= 0; return x; },
    below(n) { return this.next() % n; },
    pick(a) { return a[this.below(a.length)]; },
  };
}

const LONG = "This is a fairly long sentence that keeps going well past the eighty column mark so that the folding logic has to break it somewhere sensible";
const STRINGS = ["", " lead", "trail ", "multi\nline", "a: b", "- x", "#c", "it's", "say \"hi\"", "both ' and \"", "true", "null", "42", "1e3", "0x1f", ".inf",
  "~", "yes", "On", LONG, "x".repeat(100), "line1\n\nline3", "x\n", "\nx", " x\n y", "tab\tin", "ctrl\u0001x", "é日本", "\u{1F600} emoji", "---",
  "a\n---\nb", "key: value\nother", "- a\n- b", "?", "?x", "@a", "`b", "%c", "[a]", "{b}", "a,b", "a #b", "x:", "x:y", "multi\n  indented\nlines",
  "ends with space \n", "  \n", "plain", "two words", "a\tb", " nbsp", "line one\nline two\nline three is a bit longer than the others on purpose to test folding of block text",
  "x\n\n", "\n\nx", "'", "\"", "a'b\"c", "\\", "back\\slash", "0.5", "-5", "+5", "1_000", "NaN", " sep", "end:", "trailing\n  ", LONG + "\n" + LONG, "a\n b\n  c\n"];
const KEYS = ["name", "description", "tools", "a", "b", "model", "key two", "x-y", "url", "title", "list", "true", "null", "?", "- x", "q:r", "long key " + "k".repeat(30), "", " pad", "it's", "multi\nkey"];
const NUMBERS = [0, 1, -5, 42, 1000000, 123456789012, 0.5, 1.5, -2.25, 0.1, 1e21, 1.5e-7, 100, -0, 3.14159, 1e-7, 2 ** 53];

function genValue(r, depth) {
  const k = r.below(depth >= 3 ? 6 : 10);
  if (k <= 2) return r.pick(STRINGS);
  if (k === 3) return r.pick(NUMBERS);
  if (k === 4) return r.below(2) === 0;
  if (k === 5) return null;
  if (k <= 7) {
    const n = r.below(5); const a = [];
    for (let i = 0; i < n; i++) a.push(genValue(r, depth + 1));
    return a;
  }
  const n = r.below(5); const o = {};
  for (let i = 0; i < n; i++) {
    let key = r.pick(KEYS);
    if (key in o) key = key + "_" + i;
    o[key] = genValue(r, depth + 1);
  }
  return o;
}

const canon = (v) => v === null ? "null" : Array.isArray(v) ? "[" + v.map(canon).join(",") + "]"
  : typeof v === "object" ? "{" + Object.keys(v).sort().map((k) => JSON.stringify(k) + ":" + canon(v[k])).join(",") + "}"
  : typeof v === "number" ? (Object.is(v, -0) ? "-0" : String(v))
  : JSON.stringify(v);

const enc = new TextEncoder();
function hash(s) {
  let h1 = 0x811c9dc5, h2 = 0x9747b28c;
  for (const b of enc.encode(s)) {
    h1 = Math.imul(h1 ^ b, 16777619) >>> 0;
    h2 = Math.imul(h2 ^ b, 0x5bd1e995) >>> 0;
    h2 = (h2 ^ (h2 >>> 13)) >>> 0;
  }
  return h1.toString(16).padStart(8, "0") + h2.toString(16).padStart(8, "0");
}

const r = Rng(0x7a3c5e91);
const lines = [];
for (let i = 0; i < CASES; i++) {
  const value = genValue(r, 0);
  const line = i + "\t" + canon(value) + "\t" + JSON.stringify(stringify(value)) + "\t" + JSON.stringify(stringify(value, { lineWidth: 0 }));
  lines.push(line);
  if (process.argv[3] !== "digest") console.log(line);
}
console.log("digest " + hash(lines.join("\n")));
