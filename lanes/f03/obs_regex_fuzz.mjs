// Differential regex fuzz: random patterns from a small grammar are run by JavaScript, and the
// result lines are folded into one FNV-1a digest. The Rust test `fuzz_digest_matches_javascript`
// in crates/zc-regex/src/js_regex.rs generates the very same cases (same PRNG, same call order)
// and must produce the same digest.
//
//   ./x js lanes/f03/obs_regex_fuzz.mjs          prints the case counts and the digest
//   ./x js lanes/f03/obs_regex_fuzz.mjs lines    also prints one hash per case, to diff against
//                                                `cargo test ... dump_fuzz_lines -- --ignored --nocapture`
//   ./x js lanes/f03/obs_regex_fuzz.mjs case 55 269   prints the pattern, flags, text and result of cases
//
// Patterns avoid what zc-regex rejects (look-around, backreferences) and capture groups under a
// quantifier (documented difference), so each line is a fact zc-regex must reproduce.
const CASES = 3000;

function mulberry32(seed) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const rnd = mulberry32(20261124);
const pick = (xs) => xs[Math.floor(rnd() * xs.length)];

const atoms = ["a", "b", "c", "1", "_", " ", "-", "\\.", ".", "\\d", "\\w", "\\s", "\\D", "\\W", "\\S", "[ab]", "[^a]", "[a-c]", "[\\d_]", "[^\\s]", "[b-]", "é", "\\u00e9", "\\x61",
  "[^\\d\\s]", "[\\w-]", "[a\\-c]", "[\\]x]", "\\/", "\\-", "\\u{61}", "\\x4", "\\cJ", "\\0", "\\p{L}", "\\P{L}", "[\\p{Ll}\\d]",
  "\\u00C9", "[\\u00e0-\\u00ff]", "É", "σ", "\\k", "\\8"];
const quants = ["", "", "", "*", "+", "?", "*?", "+?", "{2}", "{1,2}", "{0,}", "??"];

// Two differences are avoided by construction: capture groups only appear where no quantifier can
// repeat them, and a quantifier is only put on a group whose body cannot match the empty string
// (JavaScript rejects an empty iteration and backtracks into the body, the regex crate accepts it).
// Every function returns [source, canMatchEmpty].
const nullableQuants = new Set(["*", "?", "*?", "??", "{0,}"]);
function term(depth, captures) {
  const r = rnd();
  if (r < 0.62) {
    const atom = pick(atoms);
    const quant = pick(quants);
    return [atom + quant, nullableQuants.has(quant)];
  }
  if (r < 0.70) return [pick(["^", "$", "\\b", "\\B"]), true];
  if (depth > 1) return [pick(atoms), false];
  if (r < 0.82 || !captures) {
    const [body, bodyEmpty] = seq(depth + 1, false);
    const [second, secondEmpty] = seq(depth + 1, false);
    const useSecond = Math.floor(rnd() * 2) === 1;
    const quant = pick(quants);
    const empty = bodyEmpty || (useSecond && secondEmpty);
    const applied = empty ? "" : quant;
    return ["(?:" + body + (useSecond ? "|" + second : "") + ")" + applied, empty || nullableQuants.has(applied)];
  }
  if (r < 0.92) {
    const [body, bodyEmpty] = seq(depth + 1, true);
    const [second, secondEmpty] = seq(depth + 1, true);
    const useSecond = Math.floor(rnd() * 2) === 1;
    return ["(" + body + (useSecond ? "|" + second : "") + ")", bodyEmpty || (useSecond && secondEmpty)];
  }
  const number = Math.floor(rnd() * 90);
  const [body, bodyEmpty] = seq(depth + 1, true);
  return ["(?<n" + number + ">" + body + ")", bodyEmpty];
}
function seq(depth, captures) {
  const n = 1 + Math.floor(rnd() * 3);
  let s = "";
  let empty = true;
  for (let i = 0; i < n; i++) {
    const [text, nullable] = term(depth, captures);
    s += text;
    empty = empty && nullable;
  }
  return [s, empty];
}

const texts = ["", "a", "ab", "abc", "aab b", "a1_b-c", "AB c", "ab\nab", "a.b", "éaÉ", "a\u{1F600}b", "  a  ", "b1", "abcabc", "a\r\nb", "_ a_1 ",
  "Éé", "σς", "p{L}Lu", "/-", "\u0001J\n0"];
const flagSets = ["", "", "i", "s", "m", "u", "iu", "im"];

const encoder = new TextEncoder();
const MASK = (1n << 64n) - 1n;
function fnv(text, start = 0xcbf29ce484222325n) {
  let hash = start;
  for (const byte of encoder.encode(text)) hash = ((hash ^ BigInt(byte)) * 0x100000001b3n) & MASK;
  return hash;
}

const seen = new Set();
const lines = [];
const cases = [];
let emitted = 0;
while (emitted < CASES) {
  const [first] = seq(0, true);
  const [second] = seq(0, true);
  const pattern = first + pick(["", "", "|" + second]);
  const flags = pick(flagSets);
  const text = pick(texts);
  const key = pattern + "/" + flags + "/" + text;
  if (seen.has(key)) continue;
  seen.add(key);
  // Documented differences: astral text read as code units, and CR as a line break.
  if (!flags.includes("u") && /[\u{10000}-\u{10FFFF}]/u.test(text) && /[.\[\\]/.test(pattern)) continue;
  if (flags.includes("m") && text.includes("\r") && /[\^$]/.test(pattern)) continue;
  let line;
  try {
    const m = new RegExp(pattern, flags).exec(text);
    line = m ? [String(m.index), m[0], ...[...m].slice(1).map((g) => (g === undefined ? "\u0002" : g))].join("\u0001") : "NONE";
  } catch {
    line = "ERR";
  }
  lines.push(line);
  cases.push({ pattern, flags, text });
  emitted++;
}
if (process.argv[2] === "case") {
  for (const wanted of process.argv.slice(3)) {
    const index = Number(wanted);
    console.log(index, JSON.stringify(cases[index]), JSON.stringify(lines[index]));
  }
}
if (process.argv[2] === "lines") {
  lines.forEach((line, index) => console.log(index, (fnv(line) & 0xffffffffn).toString(16).padStart(8, "0")));
}
let digest = 0xcbf29ce484222325n;
for (const line of lines) digest = fnv(line + "\n", digest);
const count = (what) => lines.filter((line) => line === what).length;
console.log(`cases ${lines.length} none ${count("NONE")} err ${count("ERR")} matched ${lines.length - count("NONE") - count("ERR")}`);
console.log("digest", "0x" + digest.toString(16).padStart(16, "0"));
