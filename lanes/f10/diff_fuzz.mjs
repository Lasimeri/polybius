// Differential generator for crates/zc-libs/src/diff.rs: the same xorshift32 case generator
// exists in the Rust test module. Each case prints one line of per-category hashes computed from
// the real jsdiff 9.0.0 output; the Rust test must print the same line for the same case.
//   ./x js lanes/f10/diff_fuzz.mjs [cases]
import {
  diffLines, diffWords, diffWordsWithSpace, diffChars, diffTrimmedLines,
  createTwoFilesPatch, structuredPatch, applyPatch, parsePatch, formatPatch,
} from "diff";

const CASES = Number(process.argv[2] ?? 600);

function Rng(seed) {
  let x = seed >>> 0;
  return {
    next() {
      x ^= x << 13; x >>>= 0;
      x ^= x >>> 17;
      x ^= x << 5; x >>>= 0;
      return x;
    },
    below(n) { return this.next() % n; },
  };
}

const VOCAB = ["a", "b", "c", "foo bar", "  indent", "", "x y z", "the quick brown fox",
  "tab\there", "é ü", "日本語 テキスト", "end.",
  "\u{1F600} smile", "  ", "foo bar"];

function genText(r) {
  const n = r.below(15);
  const eol = r.below(4) === 0 ? "\r\n" : "\n";
  const lines = [];
  for (let i = 0; i < n; i++) lines.push(VOCAB[r.below(VOCAB.length)]);
  let text = lines.join(eol);
  if (n > 0 && r.below(4) !== 0) text += eol;
  return text;
}

function mutate(r, text) {
  const parts = text.split("\n");
  const ops = 1 + r.below(4);
  for (let k = 0; k < ops; k++) {
    const at = r.below(parts.length + 1);
    const kind = r.below(3);
    if (kind === 0) { if (at < parts.length) parts.splice(at, 1); }
    else if (kind === 1) parts.splice(at, 0, VOCAB[r.below(VOCAB.length)]);
    else if (at < parts.length) parts[at] = VOCAB[r.below(VOCAB.length)];
  }
  return parts.join("\n");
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

const encChanges = (cs) => cs === undefined ? "ABORT" :
  cs.map((c) => (c.added ? "+" : c.removed ? "-" : "=") + c.count + "[" + c.value + "]").join(",");

const safe = (f) => { try { const v = f(); return v === false ? "FALSE" : String(v); } catch (e) { return "THROW:" + e.message; } };

const NOCONV = { autoConvertLineEndings: false, fuzzFactor: 0 };
const lineOptions = [
  {}, { ignoreWhitespace: true }, { ignoreCase: true }, { ignoreNewlineAtEof: true },
  { stripTrailingCr: true }, { newlineIsToken: true }, { oneChangePerToken: true },
];

const r = Rng(0x2545f491);
const all = [];
for (let i = 0; i < CASES; i++) {
  const old = genText(r);
  const next = r.below(5) === 0 ? genText(r) : mutate(r, old);
  const ctx = [0, 1, 3, 4][r.below(4)];
  const damaged = mutate(r, old);
  const opts = lineOptions[i % lineOptions.length];
  const cat = {};
  cat.L = hash(safe(() => encChanges(diffLines(old, next, opts))));
  cat.T = hash(safe(() => encChanges(diffTrimmedLines(old, next))));
  cat.W = hash(safe(() => encChanges(diffWords(old, next, i % 5 === 0 ? { ignoreCase: true } : {}))));
  cat.S = hash(safe(() => encChanges(diffWordsWithSpace(old, next))));
  cat.C = old.length <= 80 && next.length <= 80
    ? hash(safe(() => encChanges(diffChars(old, next)))) : "-";
  const patchText = createTwoFilesPatch("a/f", "b/f", old, next, "h1", "h2", { context: ctx });
  cat.P = hash(patchText);
  const sp = structuredPatch("f", "f", old, next, undefined, undefined, { context: ctx });
  cat.A = hash([
    safe(() => applyPatch(old, sp, NOCONV)),
    safe(() => applyPatch(damaged, sp, NOCONV)),
    safe(() => applyPatch(damaged, sp)),
    safe(() => applyPatch(damaged, sp, { fuzzFactor: 2 })),
    safe(() => applyPatch(old, sp, { fuzzFactor: 1, autoConvertLineEndings: false })),
  ].join("\u0001"));
  cat.R = hash(safe(() => formatPatch(parsePatch(patchText))));
  console.log(i + " " + Object.entries(cat).map(([k, v]) => k + ":" + v).join(" "));
  all.push(Object.values(cat).join(""));
}
console.log("digest " + hash(all.join("\n")));
