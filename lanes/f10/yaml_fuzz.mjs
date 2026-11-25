// Differential generator for crates/zc-libs/src/yaml.rs (parse side): the same xorshift32
// generator exists in the Rust test module. One line per case: index, the input as JSON, and
// either the canonical value (keys sorted) or the first error as `ERR code line:col`.
//   ./x js lanes/f10/yaml_fuzz.mjs [cases]            full lines
//   ./x js lanes/f10/yaml_fuzz.mjs [cases] digest     only the digest of all lines
import { parse } from "yaml";

const CASES = Number(process.argv[2] ?? 400);
const DIGEST_ONLY = process.argv[3] === "digest" || process.argv[3] === "class";
process.removeAllListeners("warning");
process.on("warning", () => {});

function Rng(seed) {
  let x = seed >>> 0;
  return {
    next() { x ^= x << 13; x >>>= 0; x ^= x >>> 17; x ^= x << 5; x >>>= 0; return x; },
    below(n) { return this.next() % n; },
    pick(a) { return a[this.below(a.length)]; },
  };
}

const KEYS = ["name", "description", "tools", "a", "b", "model", "key two", "x-y", "url", "title", "list", "true", "null", "~", "?", "- x", "q:r"];
const SCALARS = ["foo", "hello world", "a: b", "x #y", "42", "0x1f", "1.5", "1e3", "true", "null", "~", "", "yes", "'single'", "\"double\"", "-", "- x",
  "[a, b]", "{a: 1}", "http://x.y/z?q=1", "10:30", "é日本", "tab\there", "@at", "*star", "&amp x", "!bang", "%pct", "|pipe", ">gt", "?q", ":colon",
  "a,b", "a, b", "#hash", "0o17", "-.inf", "'it''s'", "\"a\\tb\"", "'multi", "a'b", "1_000", ".5", "+1", "0.10", "True", "NULL", "Fix: the bug", "word  spaced",
  "trailing ", "!!str 5", "!!int '7'", "&anc val", "*anc", "\"a\\u00e9\\x41\"", "'a  b'", "- ", "key: [", "]", "}"];
const FLOW_ITEMS = ["a", "b", "1", "true", "'q'", "\"d\"", "x y", "a: 1", "k: v", "[n]", "{m: 2}", "~", ""];
const COMMENTS = ["# note", "#c", "#", "# two  spaces"];

function indentOf(n) { return " ".repeat(n); }

function entryValue(r, depth, indent) {
  const k = r.below(11);
  if (k <= 3) return " " + r.pick(SCALARS) + (r.below(5) === 0 ? " " + r.pick(COMMENTS) : "");
  if (k === 4) {
    const n = r.below(4); const items = [];
    for (let i = 0; i < n; i++) items.push(r.pick(FLOW_ITEMS));
    const sep = r.below(6) === 0 ? ",\n" + indentOf(indent + 2) : ", ";
    return " [" + items.join(sep) + "]";
  }
  if (k === 5) {
    const n = r.below(3); const items = [];
    for (let i = 0; i < n; i++) items.push(r.pick(KEYS) + ": " + r.pick(FLOW_ITEMS));
    return " {" + items.join(", ") + "}";
  }
  if (k === 6 && depth < 3) return "\n" + blockMap(r, depth + 1, indent + (r.below(5) === 0 ? 3 : 2)).join("\n");
  if (k === 7 && depth < 3) {
    const same = r.below(3) === 0;
    return "\n" + blockSeq(r, depth + 1, same ? indent : indent + 2).join("\n");
  }
  if (k === 8) {
    const style = r.pick(["|", ">", "|-", ">-", "|+", ">+", "|2", "> # c"]);
    const n = 1 + r.below(3); const lines = [];
    for (let i = 0; i < n; i++) lines.push(indentOf(indent + 2 + (r.below(4) === 0 ? 1 : 0)) + r.pick(["text", "more text", "", "  indented", "x: y"]));
    return " " + style + "\n" + lines.join("\n");
  }
  if (k === 9) return r.below(2) === 0 ? "" : " " + r.pick(COMMENTS);
  return " " + r.pick(SCALARS);
}

function maybeGap(r, indent, lines) {
  const g = r.below(12);
  if (g === 0) lines.push("");
  else if (g === 1) lines.push(indentOf(indent) + r.pick(COMMENTS));
}

function blockMap(r, depth, indent) {
  const n = 1 + r.below(4); const lines = []; const used = new Set();
  for (let i = 0; i < n; i++) {
    let key = r.pick(KEYS);
    if (used.has(key) && r.below(8) !== 0) key = key + i;
    used.add(key);
    maybeGap(r, indent, lines);
    lines.push(indentOf(indent) + key + ":" + entryValue(r, depth, indent));
  }
  return lines;
}

function blockSeq(r, depth, indent) {
  const n = 1 + r.below(4); const lines = [];
  for (let i = 0; i < n; i++) {
    maybeGap(r, indent, lines);
    const k = r.below(6);
    if (k <= 2) lines.push(indentOf(indent) + "- " + r.pick(SCALARS));
    else if (k === 3 && depth < 3) lines.push(indentOf(indent) + "- " + blockMap(r, depth + 1, indent + 2).join("\n").trimStart());
    else if (k === 4 && depth < 3) lines.push(indentOf(indent) + "-\n" + blockMap(r, depth + 1, indent + 2).join("\n"));
    else lines.push(indentOf(indent) + "-");
  }
  return lines;
}

const EDITS = [":", "-", "[", "]", "{", "}", "\"", "'", "#", "&", "*", "!", "|", ">", "\n", " ", "\t", ",", "?", "%", "@"];
function mutate(r, text) {
  const k = r.below(3);
  const at = r.below(text.length + 1);
  if (k === 0 && at < text.length) return text.slice(0, at) + text.slice(at + 1);
  if (k === 1) return text.slice(0, at) + r.pick(EDITS) + text.slice(at);
  if (at < text.length) return text.slice(0, at) + r.pick(EDITS) + text.slice(at + 1);
  return text;
}

function genDoc(r) {
  const k = r.below(10);
  let lines;
  if (k < 6) lines = blockMap(r, 0, 0);
  else if (k < 8) lines = blockSeq(r, 0, 0);
  else lines = [r.pick(SCALARS)];
  let text = lines.join("\n");
  if (r.below(10) === 0) text = "---\n" + text;
  if (r.below(3) !== 0) text += "\n";
  if (r.below(4) === 0) text = mutate(r, text);
  if (r.below(8) === 0) text = mutate(r, text);
  return text;
}

const canon = (v) => v === null ? "null" : Array.isArray(v) ? "[" + v.map(canon).join(",") + "]"
  : typeof v === "object" ? "{" + Object.keys(v).sort().map((k) => JSON.stringify(k) + ":" + canon(v[k])).join(",") + "}"
  : typeof v === "number" ? (Number.isFinite(v) ? String(Object.is(v, -0) ? 0 : v) : "null")
  : JSON.stringify(v);

const CLASS_ONLY = process.argv[3] === "class";
function outcome(src) {
  try { return "OK " + canon(parse(src)); }
  catch (e) {
    if (CLASS_ONLY) return "ERR";
    return "ERR " + (e.code ?? e.name) + (e.linePos ? " " + e.linePos[0].line + ":" + e.linePos[0].col : "");
  }
}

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

const r = Rng(0x1f2e3d4c);
const all = [];
for (let i = 0; i < CASES; i++) {
  const src = genDoc(r);
  const result = outcome(src);
  const line = i + "\t" + JSON.stringify(src) + "\t" + result;
  all.push(line);
  if (!DIGEST_ONLY) console.log(line);
}
console.log("digest " + hash(all.join("\n")));
