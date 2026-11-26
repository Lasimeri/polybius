// Lane r1 observation script: what the `i` flag means with and without `u` (ECMAScript
// Canonicalize). Prints the CASE table of crates/zc-regex/tests/lookaround.rs.
//
// usage: ./x js lanes/r1/case_probe.mjs     (bun, JavaScriptCore)
//        node lanes/r1/case_probe.mjs       (V8; must print the same table)
//
// Row: pattern, flags, input, exec result (UTF-16 index and whole match) or None. Patterns with a
// backreference or lookaround run on zc-regex's backtracking matcher, the others on the automaton.

function rustStr(s) {
  let out = '"';
  for (const ch of s) {
    const cp = ch.codePointAt(0);
    if (ch === '"') out += '\\"';
    else if (ch === "\\") out += "\\\\";
    else if (cp < 0x20 || cp >= 0x7f) out += "\\u{" + cp.toString(16) + "}";
    else out += ch;
  }
  return out + '"';
}

const K = "K"; // KELVIN SIGN
const LS = "ſ"; // LATIN SMALL LETTER LONG S
const singles = [
  ["k", ["K", K]],
  ["K", ["k", K]],
  [K, ["k", "K"]],
  ["s", ["S", LS]],
  [LS, ["s", "S"]],
  ["ß", ["ẞ", "SS", "ss"]],
  ["ẞ", ["ß"]],
  ["σ", ["Σ", "ς"]],
  ["ς", ["Σ", "σ"]],
  ["µ", ["Μ", "μ"]],
  ["μ", ["µ", "Μ"]],
  ["i", ["I", "İ", "ı"]],
  ["ı", ["I", "i"]],
  ["İ", ["i", "I"]],
  ["ǅ", ["Ǆ", "ǆ"]],
  ["ÿ", ["Ÿ"]],
  ["ﬀ", ["FF", "ff"]],
  ["é", ["É"]],
  ["\u{10428}", ["\u{10400}"]],
  ["Å", ["å", "Å"]],
  ["ᲀ", ["в", "В"]],
  ["ϴ", ["θ", "Θ", "ϑ"]],
];

const rows = [];
const add = (pattern, flags, text) => {
  const m = new RegExp(pattern, flags).exec(text);
  rows.push(`    (${rustStr(pattern)}, ${rustStr(flags)}, ${rustStr(text)}, ${m ? `Some((${m.index}, ${rustStr(m[0])}))` : "None"}),`);
};
// One \uXXXX per UTF-16 code unit (an astral character becomes a surrogate pair escape).
const esc = (c) =>
  /^[A-Za-z0-9]$/.test(c)
    ? c
    : Array.from({ length: c.length }, (_, i) => "\\u" + c.charCodeAt(i).toString(16).padStart(4, "0")).join("");
for (const flags of ["i", "iu"]) {
  for (const [c, others] of singles) {
    const lit = flags === "iu" && c.codePointAt(0) > 0xffff ? `\\u{${c.codePointAt(0).toString(16)}}` : esc(c);
    for (const o of others) {
      add(`^${lit}$`, flags, o);
      add(`^[${lit}]$`, flags, o);
      add(`^(${lit})\\1$`, flags, c + o);
    }
  }
  for (const [pattern, texts] of [
    ["[a-z]+", ["ABC", K, LS]],
    ["[^k]", ["K", K]],
    ["[^a-z]", ["A", K]],
    ["\\w", [K, LS, "é"]],
    ["\\W", [K, LS]],
    ["[\\w]", [K]],
    ["\\bS", [LS + "S"]],
    ["[A-Z]", ["ı", "ſ", "K"]],
    ["\\u212a(?=x)", ["kx", "Kx"]],
    ["(?<=s)x", [LS + "x"]],
  ]) {
    for (const t of texts) add(pattern, flags, t);
  }
}
console.log("const CASE: &[CaseRow] = &[\n" + rows.join("\n") + "\n];");
console.error(`${rows.length} rows (${typeof Bun === "undefined" ? "V8" : "JavaScriptCore"})`);
